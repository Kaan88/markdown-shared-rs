//! What an application asks of the host about its windows: open one, close one, reach one from
//! a call that came with another, bring one in front. All of it is on [`Cx`], beside the calls
//! that work in the window a call came with (`cx.rs`).
//!
//! A window is made at once, so that a failure is the answer of the call that asked for it, and
//! shown when that call has returned: its first frame is the application's to draw. Closing and
//! bringing forward wait for the end of the call too.

use winit::window::Window;

use super::Config;
use super::config::Inherited;
use super::cx::Cx;
use super::desk::{Away, Desk, Forward};
use super::pane::{self, Opening, Pane};
use super::windows::{OpenError, WindowKey};

impl<M: Send + 'static> Cx<'_, M> {
    /// Opens another window, made as `config` says, and answers its key. The application's
    /// [`event`](super::App::event), [`draw`](super::App::draw) and the rest are called for it as
    /// for the first one; [`window_key`](Cx::window_key) says which window a call is about.
    ///
    /// The window exists when this returns, still hidden: put it in the application's books and
    /// set it up with [`with_window`](Cx::with_window) (a backdrop, a timer). Its first frame is
    /// drawn and it is shown when the call this was asked in has returned. One that opens by itself
    /// while the person works elsewhere does not take the keyboard with
    /// [`Config::activate`]`(false)`.
    ///
    /// **Over an owner that is hidden or minimized** ([`Config::owned_by`], [`Config::modal_to`])
    /// it is shown only when the owner is seen again: a question asked in a dialog over a window in
    /// the tray would wait there unseen. [`bring_forward`](Cx::bring_forward) with the new key
    /// shows both, or the window is opened without an owner. (Off Windows a minimized owner does
    /// not keep it back.)
    ///
    /// What `config` leaves unsaid is taken from the window this call came with: the fonts, the
    /// app id, the dark mode as it is now with whether it is kept ([`set_dark`](Cx::set_dark)),
    /// and the background mode. While no window is open, that is what the first window had, with
    /// the dark mode set last in any; no [`Event::Theme`](super::Event::Theme) comes then, so an
    /// application that follows the system gives [`Config::dark`]. `size`, `min_size`, the corners
    /// and the others are the config's.
    ///
    /// On an error nothing is left of the attempt, the other windows go on, and a later call may
    /// succeed. Not from [`draw`](super::App::draw) or
    /// [`accessibility`](super::App) ([`OpenError::NotNow`]).
    pub fn open_window(&mut self, mut config: Config) -> Result<WindowKey, OpenError> {
        if self.desk.one_window && self.desk.book.len() > 0 {
            return Err(OpenError::OneWindow);
        }
        let no_window = self.stands_in();
        let (Some(el), Some(fonts)) = (self.el, self.gfx.as_deref_mut()) else {
            return Err(OpenError::NotNow);
        };
        if self.desk.exit || self.drawing.is_some() {
            return Err(OpenError::NotNow);
        }
        if config.owner.is_some_and(|o| !self.desk.book.is_open(o)) {
            return Err(OpenError::NoOwner);
        }
        config.inherit(if no_window {
            self.desk.kept.clone()
        } else {
            Inherited {
                app_id: self.config.app_id.clone(),
                dark: self.st.dark,
                dark_pinned: self.st.dark_pinned,
                background: self.st.background,
            }
        });
        config.fit_min_size();
        let fonts = if config.fonts.is_some() {
            fonts.index(&config)
        } else {
            self.st.fonts
        };
        let key = self.desk.book.next_key();
        // Also one that a call further out is at work in (`Desk::window`): without the system's
        // window of it the new one could lie behind the owner it blocks.
        let owner = match config.owner {
            Some(o) => {
                let (window, margin) = self.desk.window(o).ok_or(OpenError::NoOwner)?;
                Some((window, super::cx::content_rect(window, margin)))
            }
            None => None,
        };
        let modal = config.modal;
        let owned_by = config.owner;
        let opening = Opening {
            key,
            owner,
            fonts,
            collect: self.desk.collect,
            gtk: super::handler::gtk(self.desk),
        };
        let pane = pane::open(el, self.proxy, config, opening)?;
        self.desk.book.add(key, owned_by, modal);
        self.desk.put(pane);
        // From two windows on: see `keep_turning` in `handler.rs`.
        #[cfg(windows)]
        crate::platform::owner::on_move(Some({
            let proxy = self.proxy.0.clone();
            std::rc::Rc::new(move || {
                let _ = proxy.send_event(super::Wake::Turn);
            })
        }));
        Ok(key)
    }

    /// A window of the application's own that is never shown and stays until the loop ends,
    /// whichever windows open and close: the one to hand a second launch's command line to
    /// ([`handover::listen`](crate::handover::listen), and `publish_window` of
    /// `mdshared_app::single_mutex`), which would be lost with a window that closes. Made when
    /// it is first asked for. On a hand-over, [`bring_forward`](Cx::bring_forward) the window
    /// that is to answer: the launch that sent it can bring only a visible one forward.
    pub fn app_window(&mut self) -> Result<&Window, OpenError> {
        if self.st.key == WindowKey::NONE {
            return Ok(self.window);
        }
        // Also while a call further out is at work in it.
        if self.desk.window(WindowKey::NONE).is_none() {
            if self.desk.one_window {
                return Err(OpenError::OneWindow);
            }
            let (Some(el), Some(fonts)) = (self.el, self.gfx.as_deref_mut()) else {
                return Err(OpenError::NotNow);
            };
            super::handler::stand_in(self.desk, fonts, el, self.proxy)?;
        }
        self.desk
            .window(WindowKey::NONE)
            .map(|(window, _)| window)
            .ok_or(OpenError::NotNow)
    }
}

impl<M: 'static> Cx<'_, M> {
    /// The window this call is about. [`WindowKey::FIRST`] in an application that never opens
    /// another; [`WindowKey::NONE`] in a call to the application as a whole
    /// ([`message`](super::App::message), [`window_closed`](super::App::window_closed)) that
    /// comes while no window is open: what is asked of the window then does nothing.
    pub fn window_key(&self) -> WindowKey {
        self.st.key
    }

    /// The open windows, oldest first. One that was asked to close is no longer among them.
    pub fn windows(&self) -> Vec<WindowKey> {
        self.desk.book.keys().collect()
    }

    /// Whether `key` names an open window.
    pub fn is_open(&self, key: WindowKey) -> bool {
        self.desk.book.is_open(key)
    }

    /// The window that owns this one ([`Config::owned_by`]).
    pub fn owner(&self) -> Option<WindowKey> {
        self.st.owner
    }

    /// Whether this window takes no input now, because a modal window of its own is open
    /// ([`Config::modal_to`]).
    pub fn blocked(&self) -> bool {
        self.desk.book.blocked(self.st.key)
    }

    /// Runs `f` with the `Cx` of the window `key`, so that everything a call may ask of its own
    /// window can be asked of another: `cx.with_window(key, |cx| cx.request_redraw_all())`. What
    /// is asked takes effect when the call that came from the host returns. `None`, and `f` not
    /// run, when the window is not open, or when this is already inside a `with_window` that
    /// began in it.
    ///
    /// [`Cx::draw`](super::App::draw)'s own things (the frost, a child's slot) are not there in
    /// `f`: it is no draw of that window.
    pub fn with_window<R>(
        &mut self,
        key: WindowKey,
        f: impl FnOnce(&mut Cx<'_, M>) -> R,
    ) -> Option<R> {
        if key == self.st.key {
            return Some(f(self));
        }
        if !self.desk.book.is_open(key) {
            return None;
        }
        let mut lent = Lent {
            pane: Some(self.desk.take(key)?),
            desk: &mut *self.desk,
        };
        let pane = lent.pane.as_deref_mut()?;
        let r = f(&mut Cx {
            window: &pane.win.window,
            config: &pane.config,
            anim: &mut pane.anim,
            timers: &mut pane.timers,
            proxy: self.proxy,
            st: &mut pane.st,
            now: self.now,
            drawing: None,
            gfx: self.gfx.as_deref_mut(),
            desk: &mut *lent.desk,
            // `None` during a draw, so that no window is made then from this `Cx` either.
            el: self.el,
        });
        Some(r)
    }

    /// Before the application hides this window: an owner it blocked is free from here on, and is
    /// given the keyboard if this window has it.
    pub(super) fn leave_owner(&mut self) {
        let key = self.st.key;
        self.desk.stay_away(key);
        let Some(owner) = self.st.owner else {
            return;
        };
        if super::run::in_front(self.window) {
            self.desk.next = Some(owner);
        }
        self.desk.fonts_due |= self.desk.book.set_away(key, Away::Hidden);
        if !self.desk.book.blocked(owner) {
            self.desk.free(owner);
        }
    }

    /// Closes the window `key` when this call has returned, and before it every window it owns.
    /// Its state, its timers and the messages still on their way to it
    /// ([`Proxy::send_to`](super::Proxy::send_to)) go with it; its owner, if it has one, gets
    /// the keyboard back. The application is told of each by
    /// [`App::window_closed`](super::App::window_closed), and after the last by
    /// [`App::last_window_closed`](super::App::last_window_closed), which decides whether it
    /// ends. False when the window is not open.
    ///
    /// The host closes no window by itself: answer
    /// [`Event::CloseRequested`](super::Event::CloseRequested) with this.
    pub fn close_window(&mut self, key: WindowKey) -> bool {
        self.desk.book.close(key)
    }

    /// Brings the window `key` in front with the keyboard when this call has returned: shown if
    /// it was hidden, restored if it was minimized, its owners with it. With a modal window over
    /// it that one comes in front. The system may refuse while the person works in another
    /// application, and flashes the taskbar button instead (Windows). In the background
    /// ([`Config::background`]) the window is shown and restored, but not raised. False when it is
    /// not open.
    pub fn bring_forward(&mut self, key: WindowKey) -> bool {
        let open = self.desk.book.is_open(key);
        if open {
            self.desk.forward = Some(Forward { key, show: true });
            // A `minimize` earlier in this call waits for its end when an owner is to go: the
            // later word counts.
            if self.desk.minimize == Some(self.desk.book.root(key)) {
                self.desk.minimize = None;
            }
        }
        open
    }

    /// Whether this call came with no window: its `Cx` is of the hidden one that stands in, which
    /// must never come on the screen.
    pub(super) fn stands_in(&self) -> bool {
        self.st.key == WindowKey::NONE
    }

    /// Whether another window than this one is open.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(super) fn has_company(&self) -> bool {
        desk_has_company(self.desk)
    }
}

/// The window a [`Cx::with_window`] works in. It goes back on the desk also when the closure
/// panics and the application catches that: lost, it would be gone from the screen while the book
/// calls it open, and a modal one would block its owner for good.
struct Lent<'a> {
    desk: &'a mut Desk,
    pane: Option<Box<Pane>>,
}

impl Drop for Lent<'_> {
    fn drop(&mut self) {
        if let Some(mut pane) = self.pane.take() {
            pane.visited = true;
            self.desk.put(pane);
        }
    }
}

fn desk_has_company(desk: &Desk) -> bool {
    desk.book.len() > 1
}

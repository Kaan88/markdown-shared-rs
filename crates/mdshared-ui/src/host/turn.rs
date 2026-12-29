//! What the loop asks of one window, whichever it is: its start and first showing, one event, the
//! work before the loop waits, and what its owner and the modal windows over it mean for it. The
//! drawing and the reduction of events they use are `run.rs`'s.
//!
//! Deliberately not here: which window is asked, and anything that concerns two windows at once
//! (`handler.rs`, `desk.rs`).

use std::time::Instant;

use winit::event::{ElementState, Ime, WindowEvent};

use super::cx::Cx;
use super::desk::{Away, Forward};
use super::run::{Turn, can_hide, fire_due_timers, in_front, quietly};
use super::{App, Event};
use crate::keys::KeyName;

/// What a window's work before the wait did, for the GLib loop that pumps winit by hand.
#[derive(Clone, Copy, Debug, Default)]
#[cfg_attr(not(all(target_os = "linux", feature = "host-gtk")), allow(dead_code))]
pub(super) struct Worked {
    /// The window was shown.
    pub(super) shown: bool,
    /// A timer came.
    pub(super) timers: bool,
}

/// Whether `event` is something a person did to the window, which a window with a modal one
/// over it is not told. Windows sends a disabled window none of the mouse and keys itself; the
/// other systems do.
///
/// What only ends a thing begun before is told: files that leave the window, a composition that
/// is committed, emptied or stopped. Kept back, the window would show a drop that is over, and
/// lose what was typed.
pub(super) fn is_input(event: &WindowEvent) -> bool {
    if let WindowEvent::Ime(ime) = event {
        return match ime {
            Ime::Enabled => true,
            Ime::Preedit(text, _) => !text.is_empty(),
            Ime::Commit(_) | Ime::Disabled => false,
        };
    }
    matches!(
        event,
        WindowEvent::CloseRequested
            | WindowEvent::KeyboardInput { .. }
            | WindowEvent::CursorMoved { .. }
            | WindowEvent::CursorEntered { .. }
            | WindowEvent::CursorLeft { .. }
            | WindowEvent::MouseInput { .. }
            | WindowEvent::MouseWheel { .. }
            | WindowEvent::Touch(_)
            | WindowEvent::TouchpadPressure { .. }
            | WindowEvent::PinchGesture { .. }
            | WindowEvent::PanGesture { .. }
            | WindowEvent::DoubleTapGesture { .. }
            | WindowEvent::RotationGesture { .. }
            | WindowEvent::DroppedFile(_)
            | WindowEvent::HoveredFile(_)
    )
}

/// `event` as the application is told it: a plain Escape in a window that closes on it
/// ([`Config::escape_closes`](super::Config::escape_closes)) is a request to close, so that the
/// application answers both in one place.
pub(super) fn asked(event: Event, escape_closes: bool) -> Event {
    match event {
        Event::Key(k)
            if escape_closes
                && !k.repeat
                && k.mods.none()
                && matches!(k.name, Some(KeyName::Escape)) =>
        {
            Event::CloseRequested
        }
        event => event,
    }
}

impl<A: App> Turn<'_, A> {
    /// The window is about to close: the application is told nothing more in it.
    pub(super) fn closing(&self) -> bool {
        let key = self.pane.st.key;
        key != super::WindowKey::NONE && !self.desk.book.is_open(key)
    }

    /// The first showing: the first frame, to the hidden window; then the tree, read from what it
    /// laid out; then shown, and presented again. An application that hid the window (a launch to
    /// the tray) is not shown; one that showed itself has already been drawn and shown by
    /// `after`. One whose owner is out of sight waits for it.
    pub(super) fn first_show(&mut self, now: Instant) {
        self.pane.fresh = false;
        if self.closing() || self.pane.st.vis.app_hidden() || self.pane.st.shown {
            return;
        }
        if self.pane.st.vis.owner_gone() {
            self.pane.put_away = true;
            return;
        }
        self.reveal(now, false);
    }

    /// Brings the window in line with the windows it hangs together with: `blocked` while a modal
    /// window of its own is open, `owner_away` while an owner is out of sight.
    pub(super) fn link(&mut self, now: Instant, blocked: bool, owner_away: Away) {
        if blocked != self.pane.st.blocked {
            self.pane.st.blocked = blocked;
            #[cfg(windows)]
            {
                use winit::platform::windows::WindowExtWindows;
                self.pane.win.window.set_enable(!blocked);
            }
            if blocked {
                // What it held and what lay under the pointer end here: the events that would
                // end them go to nobody now.
                self.tell_lost(now);
                if std::mem::take(&mut self.pane.pointer_seen) {
                    self.pane.cursor.forget();
                    self.call(now, |app, cx| app.event(cx, Event::PointerLeave));
                }
            }
        }
        if owner_away == self.pane.owner_away {
            return;
        }
        self.pane.owner_away = owner_away;
        let gone = owner_away.takes_along(cfg!(windows));
        let seen = self.pane.st.vis.set_owner_gone(gone);
        let on = self.pane.st.shown && !self.pane.st.vis.app_hidden();
        if owner_away == Away::Hidden && on && can_hide(&self.pane.win.window) {
            // The system hides owned windows with a minimized owner, not with a hidden one.
            if self.in_front() {
                self.desk.next = self.desk.book.owner_in_sight(self.pane.st.key);
            }
            self.pane.st.children.cancel_covers();
            let window = &self.pane.win.window;
            quietly(self.pane.st.background, || window.set_visible(false));
            self.pane.st.on_screen = false;
            self.pane.st.focused = false;
            self.pane.put_away = true;
        }
        if !gone {
            if seen {
                self.pane.st.damage.all();
            }
            if std::mem::take(&mut self.pane.put_away) && !self.pane.st.vis.app_hidden() {
                self.keep_front();
                self.reveal(now, false);
            }
        }
        self.after();
    }

    /// Before this window comes back on the screen with its owner, which the system takes for a
    /// reason to give it the keyboard: an owner that has it keeps it (or the modal window over
    /// the owner has it).
    fn keep_front(&mut self) {
        if self.desk.next.is_some() {
            return;
        }
        let desk = &*self.desk;
        let front = |k: &super::WindowKey| desk.window(*k).is_some_and(|(w, _)| in_front(w));
        self.desk.next = desk.book.chain(self.pane.st.key).into_iter().rfind(front);
    }

    /// Brings the window back: not minimized and, with `show`, shown if the application hid it.
    pub(super) fn bring_back(&mut self, now: Instant, show: bool) {
        if show && self.pane.st.vis.app_hidden() {
            self.show(now);
        }
        if !self.pane.st.vis.app_hidden() && self.pane.win.window.is_minimized() == Some(true) {
            // Only a minimized window: `restore` would also make a maximized one smaller.
            self.call(now, |_, cx| cx.restore());
            // The `Resized` that says so comes later. A window it owns, opened meanwhile, is to be
            // on the screen before it is given the keyboard.
            self.read_window();
        }
    }

    /// Puts the window in front with the keyboard, if it can be seen. It shows and restores
    /// nothing: a window the application hid or a person minimized is left as it is, which is
    /// what a dialog that closes wants of its owner. In the background it does nothing.
    pub(super) fn activate(&mut self) {
        let window = &self.pane.win.window;
        let unseen = !self.pane.st.on_screen
            || window.is_visible() == Some(false)
            || window.is_minimized() == Some(true);
        if self.closing() || self.pane.st.background || unseen {
            return;
        }
        #[cfg(windows)]
        if let Some(h) = super::run::hwnd(window)
            && !crate::platform::owner::in_front(h)
        {
            crate::platform::owner::bring_forward(h);
        }
        #[cfg(not(windows))]
        window.focus_window();
    }

    /// Whether the person is working in this window: it, or a native child of it, has the
    /// keyboard.
    pub(super) fn in_front(&self) -> bool {
        in_front(&self.pane.win.window)
    }

    /// One event of the window.
    pub(super) fn window_event(&mut self, event: WindowEvent) {
        #[cfg(all(feature = "a11y", windows))]
        {
            let win = &mut self.pane.win;
            win.adapter.process_event(&win.window, &event);
        }
        let pressed = matches!(
            event,
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                ..
            }
        );
        let key = self.pane.st.key;
        if self.pane.st.blocked {
            // Pressed, asked to close or given the keyboard: the modal window over it answers.
            if pressed
                || matches!(
                    event,
                    WindowEvent::CloseRequested | WindowEvent::Focused(true)
                )
            {
                self.desk.forward = Some(Forward { key, show: false });
            }
            // Files held over the window since before, and let go of now: they are not taken, and
            // no cancel comes after a drop.
            if matches!(event, WindowEvent::DroppedFile(_))
                && std::mem::take(&mut self.pane.hovered)
            {
                self.tell(Instant::now(), Event::FileHoverCancelled);
            }
            if is_input(&event) {
                return;
            }
        }
        match event {
            WindowEvent::HoveredFile(_) => self.pane.hovered = true,
            WindowEvent::HoveredFileCancelled | WindowEvent::DroppedFile(_) => {
                self.pane.hovered = false;
            }
            _ => {}
        }
        // A press in the window takes the keyboard back from a native child. With layers, a
        // press on a layer's content with nothing drawn over it is the content's, and does not.
        #[cfg(not(feature = "layers"))]
        let takes = pressed && self.pane.config.native_children;
        #[cfg(feature = "layers")]
        let takes = pressed && {
            #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
            let open = self.pane.st.layers.as_ref().map(|layers| {
                let s = self.pane.st.scale;
                // A press with no place seen for the pointer (none yet, or it left) is not
                // known to be on a layer's content: it takes the keyboard back.
                let at = self.pane.pointer_seen.then(|| {
                    (
                        (self.pane.pointer.0 * s).floor() as i64,
                        (self.pane.pointer.1 * s).floor() as i64,
                    )
                });
                layers.open_at(&self.pane.win.bmp, at)
            });
            #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
            let open = None;
            super::layers::press_takes_focus(self.pane.config.native_children, open)
        };
        if takes {
            self.pane.st.children.focus_parent();
        }
        let now = Instant::now();
        self.call(now, |app, cx| app.raw(cx, &event));
        if matches!(event, WindowEvent::Destroyed) {
            // Not by the host, which would have taken the window from the desk first: the system
            // took it. It counts as closed.
            self.desk.book.close(key);
            return;
        }
        if let Some(ev) = self.reduce(now, event) {
            self.tell(now, ev);
        }
    }

    /// Tells the application a reduced event.
    pub(super) fn tell(&mut self, now: Instant, event: Event) {
        let event = asked(event, self.pane.st.escape_closes);
        let lost = event == Event::Focus(false);
        self.call(now, |app, cx| app.event(cx, event));
        if lost {
            self.tell_lost(now);
        }
    }

    /// The window's part of a loop turn's end, before the application is asked whether it goes
    /// on: what came in this turn as a whole, and every deadline that has come.
    pub(super) fn work(&mut self, now: Instant) -> Worked {
        let mut worked = Worked::default();
        // Winit does not send another Focused(false) when the main window deactivates
        // while a child owns the keyboard. Reconcile on loop turns, with no polling timer.
        self.settle_child_focus(now);
        // The layers' system side was dropped in this turn: the application attaches again.
        #[cfg(feature = "layers")]
        if std::mem::take(&mut self.pane.st.layers_reset) {
            self.call(now, |app, cx| app.event(cx, Event::LayersRebuilt));
            // Told: what the old targets pointed at was kept alive until here.
            #[cfg(any(windows, target_os = "macos"))]
            if let Some(layers) = self.pane.st.layers.as_mut() {
                layers.released();
            }
        }
        // A show asked for from a draw (where `after` does not run) is done here.
        if std::mem::take(&mut self.pane.st.show) {
            worked.shown = true;
            self.show(now);
        }
        // The files of a drop that came in this turn go to the application as one event.
        if let Some(drop) = self.pane.drops.take() {
            self.call(now, |app, cx| app.event(cx, Event::FilesDropped(drop)));
        }
        let hidden = self.pane.st.vis.hidden();
        let due = self.pane.st.deadlines.take_due(now, hidden);
        if due.anim {
            let moving = self.pane.st.animated.take();
            let (w, h) = (self.pane.win.bmp.width, self.pane.win.bmp.height);
            // Motion named wholly outside the window would give a frame with nothing to draw,
            // and so no new deadline: the animation would stop. The whole window is drawn.
            if moving.is_empty() || moving.device(self.pane.st.scale, w, h).is_none() {
                self.pane.st.damage.all();
            } else {
                self.pane.st.damage.merge(moving);
            }
        }
        if due.timer {
            self.call(now, |app, cx| app.event(cx, Event::Wake(now)));
        }
        // Named timers come whether or not the window is seen: the names due when the turn
        // begins, each still waiting and due when its turn comes. Anything set meanwhile,
        // even at `now`, waits for the next turn, so re-arming from a callback cannot spin.
        let fired = !self.closing() && {
            let key = self.pane.st.key;
            let window = &self.pane.win.window;
            let config = &self.pane.config;
            let st = &mut self.pane.st;
            let anim = &mut self.pane.anim;
            let gfx = &mut *self.gfx;
            let desk = &mut *self.desk;
            let el = self.el;
            let proxy = self.proxy;
            let app = &mut *self.app;
            fire_due_timers(&mut self.pane.timers, now, |timers, name| {
                {
                    let mut cx = Cx {
                        window,
                        config,
                        anim: &mut *anim,
                        timers: &mut *timers,
                        proxy,
                        st: &mut *st,
                        now,
                        drawing: None,
                        gfx: Some(&mut *gfx),
                        desk: &mut *desk,
                        el,
                    };
                    app.timer_fired(&mut cx, name);
                }
                !desk.exit && (key == super::WindowKey::NONE || desk.book.is_open(key))
            })
        };
        if fired {
            self.after();
        }
        worked.timers = due.timer || fired;
        worked
    }

    /// The last of a loop turn's end: frames are asked for, and the instant this window must be
    /// woken at next is answered.
    pub(super) fn before_wait(&mut self) -> Option<Instant> {
        // An application that hid or showed the window in a timer callback changed this.
        let hidden = self.pane.st.vis.hidden();
        let pane = &mut *self.pane;
        let next =
            pane.st
                .children
                .before_wait(Instant::now(), &pane.st.deadlines, &pane.timers, hidden);
        // A held layer frame is committed at its instant, and the loop wakes for it.
        #[cfg(all(feature = "layers", windows))]
        let next = super::desk::earliest([next, self.release_due_layers(Instant::now())]);
        self.repaint_released_covers();
        // New frames of the layers' content, presented under the frame the window has.
        #[cfg(all(feature = "layers", target_os = "linux"))]
        self.present_layers();
        self.ask_frame();
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::KeyPress;
    use crate::keys::Mods;

    fn escape(mods: Mods, repeat: bool) -> Event {
        Event::Key(KeyPress {
            name: Some(KeyName::Escape),
            mods,
            text: Some("\u{1b}".into()),
            repeat,
        })
    }

    #[test]
    fn a_plain_escape_asks_a_dialog_to_close_and_nothing_else_does() {
        let plain = escape(Mods::default(), false);
        assert_eq!(asked(plain.clone(), true), Event::CloseRequested);
        // A window that keeps its keys gets it as it came.
        assert_eq!(asked(plain.clone(), false), plain);
        // Held down from the window before (which it just closed), or with a modifier.
        let held = escape(Mods::default(), true);
        assert_eq!(asked(held.clone(), true), held);
        let shift = Mods {
            shift: true,
            ..Mods::default()
        };
        let shifted = escape(shift, false);
        assert_eq!(asked(shifted.clone(), true), shifted);
        let other = Event::Key(KeyPress {
            name: Some(KeyName::Enter),
            mods: Mods::default(),
            text: None,
            repeat: false,
        });
        assert_eq!(asked(other.clone(), true), other);
        assert_eq!(asked(Event::PointerLeave, true), Event::PointerLeave);
    }

    #[test]
    fn a_blocked_window_is_told_what_the_system_does_but_not_what_a_person_does() {
        use winit::event::{DeviceId, MouseButton};
        let press = WindowEvent::MouseInput {
            device_id: DeviceId::dummy(),
            state: ElementState::Pressed,
            button: MouseButton::Left,
        };
        for input in [
            press,
            WindowEvent::CloseRequested,
            WindowEvent::HoveredFile("a".into()),
            WindowEvent::DroppedFile("a".into()),
            WindowEvent::Ime(Ime::Enabled),
            WindowEvent::Ime(Ime::Preedit("a".into(), None)),
            WindowEvent::CursorLeft {
                device_id: DeviceId::dummy(),
            },
        ] {
            assert!(is_input(&input), "{input:?}");
        }
        for system in [
            WindowEvent::Focused(true),
            WindowEvent::Focused(false),
            WindowEvent::RedrawRequested,
            WindowEvent::Occluded(true),
            WindowEvent::ThemeChanged(winit::window::Theme::Dark),
            WindowEvent::Resized(winit::dpi::PhysicalSize::new(3, 4)),
            WindowEvent::Moved(winit::dpi::PhysicalPosition::new(3, 4)),
            WindowEvent::Destroyed,
            // What ends a thing a person began before.
            WindowEvent::HoveredFileCancelled,
            WindowEvent::Ime(Ime::Preedit(String::new(), None)),
            WindowEvent::Ime(Ime::Commit("a".into())),
            WindowEvent::Ime(Ime::Disabled),
        ] {
            assert!(!is_input(&system), "{system:?}");
        }
    }
}

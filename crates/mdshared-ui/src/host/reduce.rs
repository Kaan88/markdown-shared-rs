//! winit's window events as the toolkit's: [`Turn::reduce`] does the host's own part of each (the
//! size read, the resize band, the click count) and answers what the application is told.
//!
//! Deliberately not here: the reductions that need no window (`input.rs`, `ime.rs`), and which
//! events a blocked window is told at all (`turn.rs`).

use std::time::Instant;

use winit::event::{ElementState, WindowEvent};

use super::file_drop::read_point;
use super::input::{button, click_slop, count_press, key, moved, wheel};
#[cfg(windows)]
use super::run::hwnd;
use super::run::{Turn, moved_position};
use super::{App, Button, Event};
use crate::keys::Mods;
#[cfg(windows)]
use crate::snap;

impl<A: App> Turn<'_, A> {
    /// winit's event as the toolkit's, after what the host does with it itself. `None` when
    /// the application is not told.
    pub(super) fn reduce(&mut self, now: Instant, event: WindowEvent) -> Option<Event> {
        let window = self.pane.win.window.clone();
        self.pane.st.children.cover_window_event(&event);
        let scale = self.pane.st.scale;
        if self.pane.child_focus.flush_before_input()
            && matches!(
                event,
                WindowEvent::MouseInput { .. }
                    | WindowEvent::MouseWheel { .. }
                    | WindowEvent::KeyboardInput { .. }
            )
        {
            self.settle_child_focus(now);
        }
        Some(match event {
            WindowEvent::CloseRequested => Event::CloseRequested,
            WindowEvent::RedrawRequested => {
                // A size taken without a `Resized` (winit on Wayland applies
                // `request_inner_size` at once and says nothing): handled as one, and the
                // application told, before this frame lays out in the old size.
                let surface = window.inner_size();
                if super::resize::unreported(
                    self.pane.surface_read,
                    (surface.width, surface.height),
                ) && let Some(ev) = self.reduce(now, WindowEvent::Resized(surface))
                {
                    self.call(now, |app, cx| app.event(cx, ev));
                }
                // One the loop did not ask for is the system's: the window needs all its
                // pixels again, from the bitmap (mdview's rule), after drawing any damage.
                let expose = !std::mem::take(&mut self.pane.requested);
                if self.pane.st.vis.hidden() {
                    return None;
                }
                let content = self.pane.win.content_size();
                let bmp = (self.pane.win.bmp.width, self.pane.win.bmp.height);
                if expose && bmp != content {
                    self.pane.st.damage.all();
                }
                self.frame(now);
                if expose {
                    self.present_all(now);
                }
                // winit 0.30 on Windows keeps back every event that arrives while the
                // application handles `RedrawRequested` and hands it over only with the next
                // event of another kind. A size the window took during the frame (a
                // `request_inner_size` from `draw` or `presented`) is such an event: its
                // `Resized` would wait, and the window stay at the old layout, until something
                // else woke the loop. One empty wake turns the loop and brings it.
                #[cfg(windows)]
                {
                    let surface = window.inner_size();
                    if super::resize::unreported(
                        self.pane.surface_read,
                        (surface.width, surface.height),
                    ) {
                        let _ = self.proxy.0.send_event(super::Wake::Turn);
                    }
                }
                return None;
            }
            WindowEvent::Resized(_) => {
                // A maximize, a restore or a tile arrives as a resize: the margin first, so the
                // size read next is the content's.
                self.sync_shadow(self.pane.st.focused);
                self.read_window();
                #[cfg(target_os = "macos")]
                self.pane.st.children.resize_appkit();
                if self.pane.st.vis.hidden() {
                    // Minimized or covered: nothing to lay out, and the size kept is the last
                    // real one. A tree kept for a frame that will not come now is built at
                    // once. A window the application hid is not OS-hidden: its new size is
                    // still delivered, so it can lay out while away.
                    let tell = self.pane.st.vis.app_hidden() && !self.pane.st.vis.os_hidden();
                    self.after();
                    if tell {
                        let (w, h) = self.pane.st.size;
                        return Some(Event::Resize { w, h });
                    }
                    return None;
                }
                self.pane.st.damage.all();
                // Bounds may have moved with the layout: the tree is asked again.
                self.pane.st.touched = true;
                let (w, h) = self.pane.st.size;
                Event::Resize { w, h }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                self.sync_shadow(self.pane.st.focused);
                self.read_window();
                self.pane.st.damage.all();
                self.pane.st.children.rescale();
                // The snap rectangle is sent in device px: again at the new scale; and the
                // accessibility tree's bounds are device px too.
                self.pane.snap_sent = None;
                self.pane.st.touched = true;
                Event::Scale(self.pane.st.scale)
            }
            WindowEvent::Moved(at) => {
                #[cfg(windows)]
                let insets = snap::outer_frame_insets(&window, true);
                #[cfg(not(windows))]
                let insets = (0, 0);
                let pos = moved_position((at.x, at.y), insets);
                return moved(pos, scale, window.is_minimized() == Some(true));
            }
            WindowEvent::ThemeChanged(t) => {
                self.read_contrast(now, false);
                Event::Theme {
                    dark: t == winit::window::Theme::Dark,
                }
            }
            WindowEvent::Occluded(occluded) => {
                if self.pane.st.vis.set_occluded(occluded) {
                    self.pane.st.damage.all();
                }
                // Hidden now, a tree kept for a frame is built at once.
                self.after();
                return None;
            }
            WindowEvent::Focused(focused) => {
                #[cfg(all(target_os = "linux", feature = "host-gtk"))]
                let focused = if !self.has_child_focus_tracking()
                    && let Some(active) = self
                        .pane
                        .st
                        .children
                        .menu_server()
                        .and_then(|s| s.host_has_focus())
                {
                    // A GTK seat grab sends winit a FocusOut/FocusIn pair while X
                    // still directs keyboard input to the very same host window.
                    if active == self.pane.st.focused {
                        return None;
                    }
                    active
                } else {
                    focused
                };
                if self.has_child_focus_tracking() {
                    if !focused {
                        // winit can call us inside WM_KILLFOCUS, before its new owner has focus.
                        self.pane.child_focus.losing();
                        return None;
                    }
                    let regained = self.pane.child_focus.gained(self.pane.st.focused);
                    #[cfg(all(target_os = "linux", feature = "host-gtk"))]
                    let regained = regained || (self.desk.gtk && self.pane.st.focused);
                    if regained {
                        self.settle_child_focus(now);
                        return None;
                    }
                }
                self.update_focus(now, focused);
                Event::Focus(focused)
            }
            WindowEvent::ModifiersChanged(m) => {
                let mods = Mods::from_winit(m.state());
                if self.has_child_focus_tracking() && self.pane.child_focus.modifiers(mods) {
                    return None;
                }
                self.pane.st.mods = mods;
                Event::Modifiers(mods)
            }
            WindowEvent::CursorMoved { position, .. } => {
                let size = window.inner_size();
                let (inset, surface) = (self.pane.win.shadow.inset(), (size.width, size.height));
                // On the shadow's margin, past the resize band: the window is not there (the
                // compositor lets such presses through to what is behind). A drag keeps going.
                // Moving out onto it is leaving the window, for hover states.
                let out = !self.pane.held.any()
                    && !inset.takes_input(position.x, position.y, surface, scale);
                let was_out = std::mem::replace(&mut self.pane.pointer_out, out);
                if out {
                    if !was_out && self.pane.pointer_seen {
                        self.pane.pointer_seen = false;
                        self.pane.cursor.forget();
                        return Some(Event::PointerLeave);
                    }
                    return None;
                }
                self.pane.pointer = inset.pointer(position.x, position.y, scale);
                self.pane.pointer_seen = true;
                let (x, y) = self.pane.pointer;
                Event::PointerMove { x, y }
            }
            WindowEvent::CursorLeft { .. } => {
                self.pane.pointer_seen = false;
                if std::mem::take(&mut self.pane.pointer_out) {
                    // Moving onto the margin already said PointerLeave.
                    return None;
                }
                self.pane.cursor.forget();
                Event::PointerLeave
            }
            // A press on the margin, or the release of one ([`Swallowed::drops`]). A press
            // passed on (an edge resize included) forgets a dropped press of its button. A
            // button the toolkit has no name for goes on to the next arm, which drops it.
            WindowEvent::MouseInput {
                state, button: b, ..
            } if button(b).is_some_and(|b| {
                self.pane
                    .swallowed
                    .drops(self.pane.pointer_out, state.is_pressed(), b)
            }) =>
            {
                return None;
            }
            WindowEvent::MouseWheel { .. } if self.pane.pointer_out => return None,
            WindowEvent::MouseInput {
                state, button: b, ..
            } => {
                let b = button(b)?;
                let (x, y) = self.pane.pointer;
                match state {
                    ElementState::Pressed => {
                        if b == Button::Left
                            && let Some(dir) = self.edge(self.pane.pointer)
                        {
                            let _ = window.drag_resize_window(dir);
                            return None;
                        }
                        let slop = click_slop(self.pane.double_click_size, scale);
                        let clicks = count_press(
                            &mut self.pane.clicks,
                            &mut self.pane.st.forget_click,
                            now,
                            (x, y),
                            b,
                            self.pane.double_click,
                            slop,
                        );
                        self.pane.held.press(b);
                        Event::Press {
                            x,
                            y,
                            button: b,
                            clicks,
                        }
                    }
                    ElementState::Released => {
                        self.pane.held.release(b);
                        Event::Release { x, y, button: b }
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } => wheel(delta, scale, self.pane.st.mods.shift),
            // Native children can forward input to the parent.
            // Check the native owner now, since ChildFocus may settle later in this turn.
            #[cfg(any(target_os = "macos", all(target_os = "linux", feature = "host-gtk")))]
            WindowEvent::KeyboardInput { .. } | WindowEvent::Ime(_)
                if self.pane.st.children.focused().is_some() =>
            {
                return None;
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state.is_pressed() => key(
                &event.logical_key,
                self.pane.st.mods,
                event.text.as_deref(),
                event.repeat,
            ),
            WindowEvent::Ime(ime) => return self.pane.st.ime.event(ime),
            WindowEvent::DroppedFile(path) if self.pane.config.file_drop_points => {
                // Kept until the turn ends; the point is read for the first file only.
                #[cfg(windows)]
                let handle = hwnd(&window);
                #[cfg(not(windows))]
                let handle = None;
                self.pane
                    .drops
                    .push(path, || read_point(handle, f64::from(scale)));
                return None;
            }
            event => return file_event(event),
        })
    }
}

/// A file dragged from the system as the toolkit's event; `None` for every other event.
pub(super) fn file_event(event: WindowEvent) -> Option<Event> {
    match event {
        WindowEvent::HoveredFile(path) => Some(Event::FileHovered(path)),
        WindowEvent::HoveredFileCancelled => Some(Event::FileHoverCancelled),
        WindowEvent::DroppedFile(path) => Some(Event::FileDropped(path)),
        _ => None,
    }
}

//! A window's frame: the damage drawn into the bitmap, the children and the layers brought along,
//! the present and its report ([`Turn::frame`]), and the asking for the next one.
//!
//! Deliberately not here: what decides that a frame is due and what it covers (`frame.rs`), and
//! when a window is shown (`run.rs`, `turn.rs`).

#[cfg(all(feature = "layers", windows))]
use std::time::Duration;
use std::time::Instant;

use mdshared_text::Bitmap;

use super::App;
use super::children::Plan;
use super::cx::{Cx, Shared};
use super::frame::{Damage, DevBox, present, wants_frame};
use super::pane::Win;
use super::presents::{Presents, Sent};
use super::run::Turn;
#[cfg(all(feature = "layers", windows))]
use super::run::hwnd;
#[cfg(all(feature = "layers", any(windows, target_os = "macos")))]
use super::run::layer_handle;
use super::timers::NamedTimers;
use crate::anim::Animator;
use crate::gfx::{Gfx, Painter, Rect};
#[cfg(all(feature = "layers", windows))]
use crate::platform;

/// `d` (device px, x0, y0, x1, y1) as a rectangle in logical px at `scale`.
pub(super) fn region_rect(d: (u32, u32, u32, u32), scale: f32) -> Rect {
    Rect::new(
        d.0 as f32 / scale,
        d.1 as f32 / scale,
        (d.2 - d.0) as f32 / scale,
        (d.3 - d.1) as f32 / scale,
    )
}

/// Paints `pieces` (device px) into `bmp`, one call each, with the painter clipped to that
/// piece: the loop [`Host::frame`] runs for an application that draws regions. `draw` is given
/// the painter, the animator, the piece in logical px and its device clip. The animator's group
/// is reset before each call, as `begin_frame` does for the one-call frame, so a group set in
/// one region's draw does not leak into the next.
#[allow(clippy::too_many_arguments)] // a drawing loop: bitmap, animator, timers and pieces
pub(super) fn paint_regions(
    bmp: &mut Bitmap,
    gfx: &mut Gfx,
    anim: &mut Animator,
    timers: &mut NamedTimers,
    key: Option<crate::frost::Key>,
    scale: f32,
    pieces: &[(u32, u32, u32, u32)],
    mut draw: impl FnMut(&mut Painter, &mut Animator, &mut NamedTimers, Rect, (i32, i32, i32, i32)),
) {
    for &dev in pieces {
        let clip = (dev.0 as i32, dev.1 as i32, dev.2 as i32, dev.3 as i32);
        let region = region_rect(dev, scale);
        anim.ungroup();
        let mut p = Painter::new(bmp, gfx, scale);
        p.set_frost_key(key);
        p.clip(region);
        draw(&mut p, anim, timers, region, clip);
    }
}

/// Numbers a draw request even if it clips away, so a caller waiting for it gets a report.
/// An expose with no draw request can repeat the bitmap without taking a new number.
pub(super) fn begin_damage(presents: &mut Presents, damage: &Damage) -> Option<u64> {
    (!damage.is_empty()).then(|| presents.begin())
}

/// One frame's order: draw every damage piece, work out the children's changes (`plan`), put
/// this frame's pixels for what those changes uncover and cover on screen (`reveal`, only when
/// the plan has any), move the children (`place`), then present the damage as always.
///
/// The native commits stay outside all damage callbacks. Why the reveal comes before the move,
/// and why the move still comes before the present: the window's present clips its children
/// out, so it can write neither under a child that is still in place (a leaving child's old
/// rectangle, before the move) nor under one that has arrived (an entering child's new
/// rectangle, after it). Presenting first would leave the leaving child's rectangle stale;
/// presenting after the move, as before this step was added, leaves the entering child's
/// rectangle stale and puts the leaving child's rectangle on screen only after the move, and
/// the compositor can show a frame in between. The reveal writes both rectangles before the
/// move ([`Children::reveal`](super::children::Children::reveal)); the present after it is
/// unchanged. A frame whose plan reveals nothing runs exactly draw, place, present. What
/// `present` answers is what this answers, so the host can report how the present went.
pub(super) fn draw_place_present<S, R>(
    state: &mut S,
    bmp: &mut Bitmap,
    draw: impl FnOnce(&mut S, &mut Bitmap),
    plan: impl FnOnce(&mut S) -> Plan,
    reveal: impl FnOnce(&S, &Plan, &Bitmap),
    place: impl FnOnce(&mut S, Plan),
    present: impl FnOnce(&S, &Bitmap) -> R,
) -> R {
    draw(state, bmp);
    let plan = plan(state);
    if !plan.reveal.is_empty() {
        reveal(state, &plan, bmp);
    }
    place(state, plan);
    present(state, bmp)
}

/// What a present lays under the frame's pixels over a slot (`frame::Under`): the content of
/// the window's layers on Linux's pixel route, nothing elsewhere and in a window without layers.
pub(super) fn under(st: &Shared) -> impl Fn(&Bitmap, &mut [u32], usize, usize, DevBox) + '_ {
    move |bmp, dst, stride, m, r| {
        #[cfg(all(feature = "layers", target_os = "linux"))]
        if let Some(layers) = st.layers.as_ref() {
            layers.lay(bmp, dst, stride, m, r);
        }
        #[cfg(not(all(feature = "layers", target_os = "linux")))]
        let _ = (st, bmp, dst, stride, m, r);
    }
}
impl<A: App> Turn<'_, A> {
    /// Draws the damage and presents it. Nothing while the window cannot be seen: the damage
    /// waits.
    pub(super) fn frame(&mut self, now: Instant) {
        if self.pane.st.vis.hidden() || self.closing() {
            return;
        }
        // A held layer frame ([`Cx::hold_layers`]) is the last one drawn until it is committed:
        // the damage waits, so the frame that follows is laid out at the size of its own time.
        // One whose time has come is committed here too (a redraw the system asks for inside
        // its sizing loop comes before the loop's own deadline would).
        #[cfg(all(feature = "layers", windows))]
        {
            let _ = self.release_due_layers(now);
            if self.layers_held() {
                return;
            }
            // A hold asked in a draw is that frame's alone: nothing left over from before.
            if let Some(layers) = self.pane.st.layers.as_mut() {
                layers.drop_hold();
            }
        }
        let win = &mut self.pane.win;
        let s = win.content_size();
        let (w, h) = (s.0.max(1), s.1.max(1));
        if win.bmp.width != w || win.bmp.height != h {
            self.pane.st.children.cancel_covers();
            let _ = self.pane.st.children.take_cover_damage();
            win.bmp = Bitmap::new(w, h);
            self.pane.st.damage.all();
        }
        if self.sync_frost() {
            self.pane.st.damage.all();
        }
        let scale = self.pane.st.scale;
        let damage = self.pane.st.damage.take();
        let Some(id) = begin_damage(&mut self.pane.st.presents, &damage) else {
            return;
        };
        let Some(union) = damage.device(scale, w, h) else {
            // The damage fell wholly outside the window: nothing is drawn or presented, but
            // `after` kept the tree for one, so it is built now. The frame still has its number
            // and says it presented nothing, so a caller waiting on it is not left waiting.
            self.report(id, Sent::Nothing, None, false, now);
            if self.pane.st.touched {
                self.refresh_tree(false);
            }
            return;
        };
        let pieces = if damage.collects() {
            damage.pieces(scale, w, h)
        } else {
            Vec::new()
        };
        // One call per rectangle only when the application asked for it and there is more than
        // one; otherwise the old one-call frame with the union, unchanged.
        let regioned = pieces.len() > 1;
        self.pane.st.animated.reset();
        let win = &mut self.pane.win;
        let Win {
            window,
            bmp,
            surface,
            shadow,
            ..
        } = win;
        let (app, gfx, anim, timers, proxy) = (
            &mut *self.app,
            self.gfx.get(self.pane.st.fonts),
            &mut self.pane.anim,
            &mut self.pane.timers,
            self.proxy,
        );
        let desk = &mut *self.desk;
        let config = &self.pane.config;
        let key = self.pane.frost.key().copied();
        // Where the content lies in the surface, for the X11 children's offset and clip.
        let (margin, radius) = shadow.clip();
        let presented: &[(u32, u32, u32, u32)] = if regioned { &pieces } else { &[union] };
        let revealed = std::cell::Cell::new(None);
        // macOS: the frame's draw (where the application may size its content), the present
        // (whose own transaction nests in this one) and the layers' work below are one Core
        // Animation change, so a slot moves and resizes with the window's pixels.
        #[cfg(all(feature = "layers", target_os = "macos"))]
        let transaction = self
            .pane
            .st
            .layers
            .as_ref()
            .map(|_| crate::platform::layers::Transaction::begin());
        let sent = draw_place_present(
            &mut self.pane.st,
            bmp,
            |st, bmp| {
                anim.begin_frame(now);
                if regioned {
                    paint_regions(
                        bmp,
                        gfx,
                        anim,
                        timers,
                        key,
                        scale,
                        presented,
                        |p, anim, timers, region, clip| {
                            #[cfg(feature = "layers")]
                            super::layers::layer_painter(p, st.layers.is_some(), key.is_some());
                            let mut cx = Cx {
                                window,
                                config,
                                anim,
                                timers,
                                proxy,
                                st,
                                now,
                                drawing: Some((clip, key.is_some())),
                                gfx: None,
                                desk: &mut *desk,
                                el: None,
                            };
                            app.draw(&mut cx, p, region);
                        },
                    );
                } else {
                    let clip = (
                        union.0 as i32,
                        union.1 as i32,
                        union.2 as i32,
                        union.3 as i32,
                    );
                    let damage = region_rect(union, scale);
                    let mut p = Painter::new(bmp, gfx, scale);
                    p.set_frost_key(key);
                    p.clip(damage);
                    #[cfg(feature = "layers")]
                    super::layers::layer_painter(&mut p, st.layers.is_some(), key.is_some());
                    let mut cx = Cx {
                        window,
                        config,
                        anim,
                        timers,
                        proxy,
                        st,
                        now,
                        drawing: Some((clip, key.is_some())),
                        gfx: None,
                        desk: &mut *desk,
                        el: None,
                    };
                    app.draw(&mut cx, &mut p, damage);
                }
                st.deadlines.anim = anim.end_frame();
            },
            |st| {
                st.children.set_surface(margin, (w, h), radius);
                let plan = st.children.plan(scale, (w, h));
                if plan.has_covers() || st.children.cover_deadline().is_some() {
                    st.children.prepare_covers(&plan);
                }
                plan
            },
            |st, plan, bmp| revealed.set(st.children.reveal(plan, bmp, key.as_ref())),
            |st, plan| st.children.apply_plan(plan),
            |st, bmp| {
                // What other presents laid since the last frame (an expose, a released cover,
                // the content alone) is not this frame's: its figures start here.
                #[cfg(all(feature = "layers", target_os = "linux"))]
                if let Some(layers) = st.layers.as_ref() {
                    layers.forget_laid();
                }
                present(surface, bmp, presented, key.as_ref(), shadow, &under(st))
            },
        );
        // Right after the frame's pixels went to the window: the layers move and the front
        // surface takes this frame's pixels over them, in one composition change.
        #[cfg(all(feature = "layers", any(windows, target_os = "macos")))]
        self.layers_after_present(id, presented, key.is_some(), &sent);
        #[cfg(all(feature = "layers", target_os = "macos"))]
        drop(transaction);
        // Linux: the content was laid under the frame in the present itself; the books take
        // this frame's slots as shown.
        #[cfg(all(feature = "layers", target_os = "linux"))]
        self.layers_after_frame(id, presented, &sent);
        self.sync_window();
        // Asked for before the frame (and kept for it by `after`), or said during it: the tree
        // reads the layout just drawn. A redraw asked for while drawing does not count.
        if self.pane.st.touched {
            self.refresh_tree(false);
        }
        self.report(id, sent, revealed.get(), false, now);
    }

    /// Brings the composition layers up to the frame just presented
    /// ([`Layers::after_present`](super::layers::Layers)): nothing without
    /// [`Config::layers`](super::Config::layers), and nothing for a frame that presented nothing. What the layers ask
    /// to have drawn again is added to the damage, and a reset of their system side is kept
    /// for the end of the turn, when the application is told. `keyed` is true while a backdrop
    /// key is in force, which keeps the front surface to the slots.
    #[cfg(all(feature = "layers", any(windows, target_os = "macos")))]
    fn layers_after_present(
        &mut self,
        frame: u64,
        presented: &[(u32, u32, u32, u32)],
        keyed: bool,
        sent: &Sent,
    ) {
        let win = &self.pane.win;
        let Some(layers) = self.pane.st.layers.as_mut() else {
            return;
        };
        let h = layer_handle(&win.window);
        let Some(h) = h.filter(|_| *sent != Sent::Nothing) else {
            // A hold asked in this frame's draw is this frame's or nothing.
            layers.drop_hold();
            return;
        };
        // On macOS the window's pixels and the layers are one transaction: a frame at a new
        // size needs no whole frame on the front.
        let whole_ok = !keyed && cfg!(windows);
        let after = layers.after_present(h, frame, &win.bmp, presented, whole_ok);
        let held = layers.held_until();
        let scale = self.pane.st.scale;
        for r in after.redraw {
            self.pane.st.damage.add(region_rect(r, scale));
        }
        if after.reset {
            self.pane.st.layers_reset = true;
            self.pane.st.damage.all();
        }
        // Only Windows holds ([`Cx::hold_layers`]).
        #[cfg(windows)]
        if let Some(until) = held {
            self.arm_hold_timer(until);
        }
        #[cfg(not(windows))]
        let _ = held;
    }

    /// Sets a system timer for a held layer frame's instant (`platform::hold_timer`): it is
    /// dispatched inside the system's modal loops too, where `about_to_wait` and its
    /// deadline do not come while the pointer is still (a border drag).
    #[cfg(all(feature = "layers", windows))]
    pub(super) fn arm_hold_timer(&self, until: Instant) {
        let Some(h) = hwnd(&self.pane.win.window) else {
            return;
        };
        let proxy = self.proxy.0.clone();
        let wake: std::rc::Rc<dyn Fn()> = std::rc::Rc::new(move || {
            let _ = proxy.send_event(super::Wake::LayersDue);
        });
        // A millisecond more: the system's timer may come a little before the instant.
        let after = until.saturating_duration_since(Instant::now()) + Duration::from_millis(1);
        platform::hold_timer::arm(h, after, wake);
    }

    /// Asks winit for a redraw when there is damage to draw, none is asked for yet, and no
    /// layer frame is held.
    pub(super) fn ask_frame(&mut self) {
        #[cfg(all(feature = "layers", windows))]
        let held = self.layers_held();
        #[cfg(not(all(feature = "layers", windows)))]
        let held = false;
        if wants_frame(self.pane.st.vis.hidden(), &self.pane.st.damage)
            && !self.pane.requested
            && !held
        {
            self.pane.requested = true;
            self.pane.win.window.request_redraw();
        }
    }

    /// Whether a layer frame is held ([`Cx::hold_layers`]): no frame is drawn meanwhile.
    #[cfg(all(feature = "layers", windows))]
    fn layers_held(&self) -> bool {
        self.pane
            .st
            .layers
            .as_ref()
            .is_some_and(|l| l.held_until().is_some())
    }

    /// Commits a held layer frame ([`Cx::hold_layers`]) whose instant has come, and answers
    /// the instant of the one still held, if any. A failed commit has the system's side let go
    /// of and the whole window drawn again; the application is told at the end of the next
    /// turn, which that redraw brings.
    #[cfg(all(feature = "layers", windows))]
    pub(super) fn release_due_layers(&mut self, now: Instant) -> Option<Instant> {
        let win = &self.pane.win;
        let layers = self.pane.st.layers.as_mut()?;
        if layers.due(now) {
            let size = win.window.inner_size();
            let window = hwnd(&win.window).map(|h| (h, (size.width, size.height)));
            if layers.release(window).is_err() {
                self.pane.st.layers_reset = true;
                self.pane.st.damage.all();
            }
        }
        self.pane.st.layers.as_ref()?.held_until()
    }

    /// Linux's pixel route after a frame: the books take its slots as shown, and a slot that
    /// moved or changed ground where the frame did not draw it is drawn again.
    #[cfg(all(feature = "layers", target_os = "linux"))]
    fn layers_after_frame(&mut self, frame: u64, presented: &[(u32, u32, u32, u32)], sent: &Sent) {
        let win = &self.pane.win;
        let Some(layers) = self.pane.st.layers.as_mut() else {
            return;
        };
        if *sent == Sent::Nothing {
            return;
        }
        let redraw = layers.after_frame(frame, &win.bmp, presented);
        let scale = self.pane.st.scale;
        for r in redraw {
            self.pane.st.damage.add(region_rect(r, scale));
        }
    }

    /// Linux's pixel route: presents what changed in the layers' content since the last turn,
    /// laid under the frame the window already has, without asking the application to draw.
    /// Nothing while the window cannot be seen (the change waits for the next frame), and
    /// nothing from a bitmap of another size than the window's content (a resize whose frame
    /// is not drawn yet, a bitmap let go of): the changes are dropped and the whole frame that
    /// is asked for lays every content.
    #[cfg(all(feature = "layers", target_os = "linux"))]
    pub(super) fn present_layers(&mut self) {
        if self.pane.st.vis.hidden() {
            return;
        }
        let win = &mut self.pane.win;
        let Some(layers) = self.pane.st.layers.as_mut() else {
            return;
        };
        let size = (win.bmp.width, win.bmp.height);
        let content = win.content_size();
        let window = (content.0.max(1), content.1.max(1));
        let rects = layers.take_changes(size, window);
        if size != window {
            // The frame that reallocates the bitmap draws everything (`frame`).
            self.pane.st.damage.all();
            return;
        }
        if rects.is_empty() {
            return;
        }
        let layers = &*layers;
        let _ = present(
            &mut win.surface,
            &win.bmp,
            &rects,
            None,
            &mut win.shadow,
            &|bmp, dst, stride, m, r| {
                layers.lay(bmp, dst, stride, m, r);
            },
        );
        // Not a frame: what it laid is not in the next frame's figures.
        layers.forget_laid();
    }

    /// Records how frame `id`'s present went and tells the application
    /// ([`App::presented`]), after everything else the frame did, so a redraw it asks for here
    /// comes in the next frame. `repeat` is true for the same pixels presented again.
    fn report(&mut self, id: u64, sent: Sent, reveal: Option<bool>, repeat: bool, now: Instant) {
        let on_screen = self.pane.st.on_screen;
        self.pane.st.children.parent_presented(&sent, on_screen);
        let report =
            self.pane
                .st
                .presents
                .finish(id, sent, reveal, on_screen, repeat, Instant::now());
        self.call(now, |app, cx| app.presented(cx, &report));
    }

    /// Presents the whole bitmap again, as it is, and reports it as a repeat of the last frame.
    pub(super) fn present_all(&mut self, now: Instant) {
        let key = self.pane.frost.key().copied();
        let win = &mut self.pane.win;
        let (w, h) = (win.bmp.width, win.bmp.height);
        let sent = present(
            &mut win.surface,
            &win.bmp,
            &[(0, 0, w, h)],
            key.as_ref(),
            &mut win.shadow,
            &under(&self.pane.st),
        );
        let id = self.pane.st.presents.drawn();
        self.report(id, sent, None, true, now);
    }
}

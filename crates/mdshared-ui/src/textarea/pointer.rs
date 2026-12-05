//! The mouse in a text area: a press places the caret, Shift+press extends the selection, a
//! double press selects a word and a triple press a paragraph; a drag extends the selection
//! (keeping the word or paragraph of a double or triple press) and scrolls when it is held past
//! the view's edge; the wheel scrolls; the scrollbars' thumbs drag and their tracks page.

use std::time::{Duration, Instant};

use parley::Affinity;

use super::hit_clip::Bounds;
use super::layout::Geo;
use super::{Area, InputArea, Outcome, TextArea};
use crate::clicks::{ClickCounter, click_slop, within};
use crate::gfx::{Gfx, Rect};
use crate::keys::Mods;
use crate::platform;

/// How often a drag held past the view's edge scrolls.
const SCROLL_INTERVAL: Duration = Duration::from_millis(16);

/// What a held press is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Grab {
    /// Selecting text; after a double or triple press, the word or paragraph it selected.
    Text { base: Option<(usize, usize)> },
    /// Dragging the vertical thumb, held `0` px below the thumb's top.
    Down(f32),
    /// Dragging the horizontal thumb, held `0` px right of the thumb's left.
    Across(f32),
}

#[derive(Clone, Copy, Debug)]
struct Held {
    start: (f32, f32),
    at: (f32, f32),
    /// The last text-edge overshoot at `at`, absent while the pane hides the text.
    overshoot: Option<(f32, f32)>,
    moved: bool,
    grab: Grab,
}

/// The pointer's state: the run of clicks, a held press, and the edge scroll's deadline.
#[derive(Clone, Debug, Default)]
pub(super) struct PointerState {
    clicks: ClickCounter,
    timing: Option<(Duration, (f32, f32))>,
    held: Option<Held>,
    /// A primary press taken by the current configured popup. A new opening cancels it.
    menu_pressed: bool,
    deadline: Option<Instant>,
    /// Where the pointer last was, for the wheel (the host's wheel has no position).
    pub last_at: Option<(f32, f32)>,
}

impl PointerState {
    pub(super) fn set_timing(&mut self, interval: Duration, slop: (f32, f32)) {
        let sane = |v: f32| if v.is_finite() { v.max(0.0) } else { 0.0 };
        self.timing = Some((interval, (sane(slop.0), sane(slop.1))));
    }

    fn timing(&self, scale: f32) -> (Duration, (f32, f32)) {
        self.timing.unwrap_or_else(|| {
            (
                platform::double_click_time(),
                click_slop(platform::double_click_size(), scale),
            )
        })
    }

    pub(super) fn is_held(&self) -> bool {
        self.held.is_some()
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.held.and(self.deadline)
    }

    fn pause_drag(&mut self) {
        self.deadline = None;
        if let Some(held) = &mut self.held {
            held.overshoot = None;
        }
    }

    /// Ends a held press and breaks the run of clicks.
    pub(super) fn cancel(&mut self) {
        self.held = None;
        self.menu_pressed = false;
        self.deadline = None;
        self.clicks.reset();
    }
}

impl TextArea {
    /// A primary (left) press at `at`. The stock menu chooses on press. A configured menu
    /// takes the press and waits for release. A press outside either menu closes it and goes
    /// no further. On the text it places the caret (with Shift, extends the
    /// selection), selects a word on a double press and a paragraph on a triple one, drops a
    /// preedit, and answers [`Outcome::Focus`]; on a scrollbar it grabs the thumb or pages
    /// toward the press ([`Outcome::Redraw`]). Elsewhere it ends a drag and answers
    /// [`Outcome::Unused`].
    pub fn press(
        &mut self,
        gfx: &mut Gfx,
        area: Area,
        at: (f32, f32),
        mods: Mods,
        now: Instant,
    ) -> Outcome {
        self.press_in(gfx, area.unclipped(), at, mods, now)
    }

    /// Starts a press only in the visible area. An open popup gets the press first. A press
    /// outside the visible area ends the grab and breaks the run of clicks.
    pub fn press_in(
        &mut self,
        gfx: &mut Gfx,
        input: InputArea,
        at: (f32, f32),
        mods: Mods,
        now: Instant,
    ) -> Outcome {
        let area = input.layout;
        self.pointer.last_at = Some(at);
        if let Some(menu) = &mut self.menu {
            if menu.configured() {
                self.pointer.menu_pressed = menu.contains(at);
                return if self.pointer.menu_pressed {
                    Outcome::Taken
                } else {
                    self.close_menu();
                    Outcome::Redraw
                };
            }
            let outcome = menu.click(at);
            return self.menu_outcome(outcome);
        }
        let Some(geo) = self.geo(area) else {
            self.pointer.cancel();
            return Outcome::Unused;
        };
        if !input.contains(at) {
            self.pointer.held = None;
            self.pointer.clicks.reset();
            if input.clip.is_some() {
                self.pointer.deadline = None;
            }
            return Outcome::Unused;
        }
        self.settle(gfx, &geo);
        let (down, across) = self.bars_in(gfx, &geo, area);
        for (bar, vertical) in [(down, true), (across, false)] {
            let Some((track, thumb)) = bar else { continue };
            if !track.contains(at.0, at.1) {
                continue;
            }
            self.pointer.clicks.reset();
            let grab = if thumb.contains(at.0, at.1) {
                if vertical {
                    at.1 - thumb.y
                } else {
                    at.0 - thumb.x
                }
            } else {
                // Page toward the press, then hold the thumb where it lands.
                if vertical {
                    let page = if at.1 < thumb.y {
                        -geo.view.h
                    } else {
                        geo.view.h
                    };
                    self.scroll_y(gfx, &geo, page);
                } else {
                    let page = if at.0 < thumb.x {
                        -geo.view.w
                    } else {
                        geo.view.w
                    };
                    self.scroll_x(&geo, page);
                }
                if vertical {
                    thumb.h / 2.0
                } else {
                    thumb.w / 2.0
                }
            };
            self.pointer.held = Some(Held {
                start: at,
                at,
                overshoot: None,
                moved: false,
                grab: if vertical {
                    Grab::Down(grab)
                } else {
                    Grab::Across(grab)
                },
            });
            return Outcome::Redraw;
        }
        let (interval, slop) = self.pointer.timing(area.scale);
        let count = self.pointer.clicks.press(now, at, (), interval, slop);
        if mods.shift {
            self.pointer.clicks.reset();
        }
        self.set_preedit(None);
        let (hit, affinity) = self.hit_point(gfx, &geo, at);
        let base = if mods.shift || count == 1 {
            self.caret = hit;
            self.affinity = affinity;
            if !mods.shift {
                self.anchor = hit;
            }
            None
        } else {
            let r = if count == 2 {
                self.buf.word_at(hit)
            } else {
                self.buf.para(self.buf.para_of(hit))
            };
            self.anchor = r.start;
            self.caret = r.end;
            self.affinity = Affinity::Downstream;
            Some((r.start, r.end))
        };
        self.goal = None;
        self.restart = true;
        self.history.seal();
        self.reveal_caret(gfx, &geo);
        self.pointer.held = Some(Held {
            start: at,
            at,
            overshoot: DragEdges::new(&geo, input).map(|edges| edges.overshoot(&geo, at)),
            moved: false,
            grab: Grab::Text { base },
        });
        self.pointer.deadline = None;
        Outcome::Focus
    }

    /// The pointer moved to `at`. An open menu takes every move. A held press extends the
    /// selection (anywhere in the window) and scrolls past the view's edges, or drags a thumb;
    /// it takes the move even when nothing changed. Otherwise [`Outcome::Unused`].
    pub fn pointer_move(
        &mut self,
        gfx: &mut Gfx,
        area: Area,
        at: (f32, f32),
        now: Instant,
    ) -> Outcome {
        self.pointer_move_in(gfx, area.unclipped(), at, now)
    }

    /// Moves a held grab using the current pane and full layout. Replay the current pointer
    /// position once when the pane moves. An open menu takes motion throughout the window.
    pub fn pointer_move_in(
        &mut self,
        gfx: &mut Gfx,
        input: InputArea,
        at: (f32, f32),
        now: Instant,
    ) -> Outcome {
        self.move_pointer(gfx, input, at, now, false)
    }

    fn move_pointer(
        &mut self,
        gfx: &mut Gfx,
        input: InputArea,
        at: (f32, f32),
        now: Instant,
        releasing: bool,
    ) -> Outcome {
        let area = input.layout;
        self.pointer.last_at = Some(at);
        if let Some(menu) = &mut self.menu {
            return changed(menu.pointer(at, now));
        }
        let Some(mut held) = self.pointer.held else {
            return Outcome::Unused;
        };
        let geo = self.geo(area);
        if geo.is_none() && input.clip.is_none() {
            return Outcome::Taken;
        }
        let stationary = at == held.at;
        let finite = at.0.is_finite() && at.1.is_finite();
        if finite {
            let (_, slop) = self.pointer.timing(area.scale);
            if !within(at, held.start, slop) {
                held.moved = true;
                self.pointer.clicks.reset();
            }
            held.at = at;
            self.pointer.held = Some(held);
        }
        let Some(geo) = geo.filter(|_| input.clip.is_none() || input.bounds().is_some()) else {
            self.pointer.pause_drag();
            return Outcome::Taken;
        };
        let moved = match held.grab {
            Grab::Down(grab) if finite => self.drag_thumb(gfx, &geo, area, at.1 - grab, true),
            Grab::Across(grab) if finite => self.drag_thumb(gfx, &geo, area, at.0 - grab, false),
            Grab::Text { base } => {
                let Some(edges) = DragEdges::new(&geo, input) else {
                    self.pointer.pause_drag();
                    return Outcome::Taken;
                };
                if !finite {
                    return Outcome::Taken;
                }
                let overshoot = edges.overshoot(&geo, at);
                // With the pointer still at the same point, changed overshoot comes from the
                // viewport moving. Record it even for jitter so a duplicate move stays a no-op.
                let outside = overshoot != (0.0, 0.0);
                let replay = stationary
                    && edges.cut()
                    && outside
                    && held.overshoot != Some(overshoot)
                    && !releasing;
                held.overshoot = Some(overshoot);
                self.pointer.held = Some(held);
                let finishing_scroll = releasing && self.pointer.deadline.is_some();
                if !held.moved && base.is_some() && !(replay || finishing_scroll) {
                    if !outside {
                        self.pointer.deadline = None;
                    }
                    return Outcome::Taken;
                }
                // Moves past the edge before the timer fires must not speed up scrolling.
                let early = outside && self.pointer.deadline.is_some_and(|d| now < d);
                if early && !(releasing && edges.cut()) {
                    return Outcome::Taken;
                }
                self.drag_step(
                    gfx,
                    &geo,
                    edges,
                    if early { (0.0, 0.0) } else { overshoot },
                    now,
                )
            }
            _ => false,
        };
        changed(moved)
    }

    /// The primary button went up at `at`: ends a held press there, extending the selection to
    /// `at` first. The run of clicks goes on, so the next press can be a double press. An open
    /// menu takes the release. A configured menu chooses the enabled row under the release
    /// point only when it took the press during that same opening. A release outside leaves
    /// the menu open.
    pub fn release(&mut self, gfx: &mut Gfx, area: Area, at: (f32, f32), now: Instant) -> Outcome {
        self.release_in(gfx, area.unclipped(), at, now)
    }

    /// Ends a held grab using the current pane. A text release uses the final visible endpoint
    /// and respects the pending scroll deadline. An open popup keeps its usual release rules.
    pub fn release_in(
        &mut self,
        gfx: &mut Gfx,
        input: InputArea,
        at: (f32, f32),
        now: Instant,
    ) -> Outcome {
        let menu_pressed = std::mem::take(&mut self.pointer.menu_pressed);
        if let Some(menu) = &mut self.menu {
            if menu.configured() && menu_pressed && menu.contains(at) {
                self.pointer.last_at = Some(at);
                let outcome = menu.click(at);
                return self.menu_outcome(outcome);
            }
            return Outcome::Taken;
        }
        if self.pointer.held.is_none() {
            return Outcome::Unused;
        }
        let outcome = self.move_pointer(gfx, input, at, now, true);
        self.pointer.held = None;
        self.pointer.deadline = None;
        match outcome {
            Outcome::Unused => Outcome::Taken,
            o => o,
        }
    }

    /// The wheel turned by `(dx, dy)` (logical px; positive moves the content right or down,
    /// as [`host::Event::Wheel`](crate::host::Event::Wheel)) with the pointer at `at`. An open
    /// menu takes it. Over the area it scrolls; [`Outcome::Redraw`] when the view moved, and
    /// [`Outcome::Unused`] when it could not (at an end), so a scrolling parent may take it.
    pub fn wheel(
        &mut self,
        gfx: &mut Gfx,
        area: Area,
        at: (f32, f32),
        (dx, dy): (f32, f32),
    ) -> Outcome {
        self.wheel_in(gfx, area.unclipped(), at, (dx, dy))
    }

    /// Scrolls when the pointer is in the visible area, or forwards the wheel to an open
    /// popup. An unused turn at the editor's scroll limit can go to the pane.
    pub fn wheel_in(
        &mut self,
        gfx: &mut Gfx,
        input: InputArea,
        at: (f32, f32),
        (dx, dy): (f32, f32),
    ) -> Outcome {
        let area = input.layout;
        if let Some(menu) = &mut self.menu {
            return changed(menu.wheel(at, dy));
        }
        let Some(geo) = self.geo(area) else {
            return Outcome::Unused;
        };
        if !input.contains(at) {
            return Outcome::Unused;
        }
        self.settle(gfx, &geo);
        let mut moved = self.scroll_y(gfx, &geo, -dy);
        moved |= self.scroll_x(&geo, -dx);
        if moved {
            Outcome::Redraw
        } else {
            Outcome::Unused
        }
    }

    /// One step of a held text drag: the caret to the pointer, the edge scroll when it is past
    /// the view, the next deadline. True when something moved.
    fn drag_step(
        &mut self,
        gfx: &mut Gfx,
        geo: &Geo,
        edges: DragEdges,
        (ex, ey): (f32, f32),
        now: Instant,
    ) -> bool {
        let Some(Held {
            at,
            grab: Grab::Text { base },
            ..
        }) = self.pointer.held
        else {
            return false;
        };
        self.pointer.deadline = None;
        let before = (self.caret, self.anchor, self.scroll);
        let pitch = geo.pitch();
        let step = |d: f32| d.signum() * (d.abs() * 0.5).clamp(2.0, 2.0 * pitch);
        let down = ey != 0.0 && self.scroll_y(gfx, geo, step(ey));
        let across = ex != 0.0 && self.scroll_x(geo, step(ex));
        let point = edges.visible.project_on_cut_sides(at, Some(edges.full));
        let (hit, affinity) = self.hit_point(gfx, geo, point);
        self.caret = hit;
        self.affinity = affinity;
        if let Some((lo, hi)) = base {
            // Every change of the text ends the press; held to the text all the same.
            let (lo, hi) = (self.buf.floor(lo), self.buf.floor(hi));
            if hit < lo {
                self.anchor = hi;
            } else {
                self.anchor = lo;
                if hit < hi {
                    self.caret = hi;
                    self.affinity = Affinity::Downstream;
                }
            }
        }
        self.restart = true;
        let more_y = down && (!edges.cut() || self.can_scroll_y(gfx, geo, ey));
        let more_x = across && (!edges.cut() || self.can_scroll_x(geo, ex));
        if more_y || more_x {
            self.pointer.deadline = now.checked_add(SCROLL_INTERVAL);
        }
        before != (self.caret, self.anchor, self.scroll)
    }

    /// The vertical (or horizontal) thumb's leading edge dragged to `to`.
    fn drag_thumb(
        &mut self,
        gfx: &mut Gfx,
        geo: &Geo,
        area: Area,
        to: f32,
        vertical: bool,
    ) -> bool {
        let (down, across) = self.bars_in(gfx, geo, area);
        let bar = if vertical { down } else { across };
        let Some((track, thumb)) = bar else {
            return false;
        };
        if vertical {
            let content = self.total_height(geo);
            let y = crate::scroll::offset_for_thumb(track, thumb.h, to, content, geo.view.h);
            self.scroll_to_y(gfx, geo, y)
        } else {
            let content = self.total_width() + 1.0;
            let x = crate::scroll::offset_for_hthumb(track, thumb.w, to, content, geo.view.w);
            let before = self.scroll.x;
            self.scroll.x = x;
            self.scroll_x(geo, 0.0);
            before != self.scroll.x
        }
    }

    /// Puts the top of the view `y` px below the top of the text (estimates included).
    pub(super) fn scroll_to_y(&mut self, gfx: &mut Gfx, geo: &Geo, y: f32) -> bool {
        let paras = self.buf.paras();
        let mut acc = 0.0;
        for i in 0..paras {
            let h = self.guess(geo, i);
            if acc + h > y || i + 1 == paras {
                return self.set_top(gfx, geo, i, y - acc);
            }
            acc += h;
        }
        false
    }

    /// Both scrollbars' tracks and thumbs in the area, the vertical first; `None` for one that
    /// is not needed.
    #[allow(clippy::type_complexity)]
    pub(super) fn bars_in(
        &mut self,
        gfx: &mut Gfx,
        geo: &Geo,
        area: Area,
    ) -> (Option<(Rect, Rect)>, Option<(Rect, Rect)>) {
        let (tp, tdy) = self.top(gfx, geo);
        let y = self.para_y(geo, tp) + tdy;
        let content_w = if geo.wrap.is_some() {
            geo.view.w
        } else {
            self.total_width() + 1.0
        };
        crate::scroll::scrollbars(
            area.rect,
            (content_w, self.total_height(geo)),
            (geo.view.w, geo.view.h),
            (self.scroll.x, y),
        )
    }

    /// Advances a drag held past the view's edge once its deadline came. True when it moved.
    pub(super) fn drag_tick(&mut self, gfx: &mut Gfx, input: InputArea, now: Instant) -> bool {
        let Some(due) = self.pointer.deadline() else {
            return false;
        };
        if now < due {
            return false;
        }
        let Some(geo) = self.geo(input.layout) else {
            if input.clip.is_some() {
                self.pointer.pause_drag();
            }
            return false;
        };
        let Some(edges) = DragEdges::new(&geo, input) else {
            self.pointer.pause_drag();
            return false;
        };
        let Some(held) = &mut self.pointer.held else {
            return false;
        };
        let overshoot = edges.overshoot(&geo, held.at);
        held.overshoot = Some(overshoot);
        self.drag_step(gfx, &geo, edges, overshoot, now)
    }
}

/// The full viewport and the part the pane exposes for a held text press.
#[derive(Clone, Copy)]
struct DragEdges {
    full: Bounds,
    visible: Bounds,
}

impl DragEdges {
    fn new(geo: &Geo, input: InputArea) -> Option<Self> {
        let full = Bounds::of(geo.view);
        let visible = if input.clip.is_some() {
            full.intersect(input.bounds()?)?
        } else {
            full
        };
        Some(Self { full, visible })
    }

    fn cut(self) -> bool {
        self.visible != self.full
    }

    /// Negative above or left, positive below or right. Wrapped text scrolls only vertically.
    fn overshoot(self, geo: &Geo, (x, y): (f32, f32)) -> (f32, f32) {
        let v = self.visible;
        let past = |at, near, far| {
            if at < near {
                at - near
            } else if at >= far {
                at - far + 1.0
            } else {
                0.0
            }
        };
        let dx = if geo.wrap.is_some() {
            0.0
        } else {
            past(x, v.left, v.right)
        };
        (dx, past(y, v.top, v.bottom))
    }
}

fn changed(moved: bool) -> Outcome {
    if moved {
        Outcome::Redraw
    } else {
        Outcome::Taken
    }
}

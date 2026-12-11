//! The drawing of the in-window menu bar ([`MenuStrip`]): the row of titles, the open menu,
//! and the joined mode, in which the open title is drawn as a tab of its menu.
//!
//! # Joined
//!
//! With [`MenuStrip::joined`] on, the open title and its menu are one shape hanging from the
//! bar, as [`menu::join_under`](crate::menu::join_under) and [`menu::join_over`](crate::menu::join_over) draw it: the title becomes a tab in
//! the menu's fill, the menu's line runs round the tab's top and sides and is opened between
//! the two, both cast one shadow, and a small curve carries the tab's side into the top of a
//! wider menu. The strip does the four steps in their order, inside [`draw_menus`]:
//!
//! 1. the tab's shadow, before the menu;
//! 2. the menu;
//! 3. the tab over the menu's top line;
//! 4. the title's text again, on the tab, in the palette's `text`, with its access key
//!    underlined when the underlines show;
//! 5. the submenus, over all of that: one that had no room beside its menu and stands over
//!    it may reach up over the tab, and a frosted one blurs the finished tab.
//!
//! Call [`draw_bar`] and [`draw_menus`] with the strip in the same state, one after the
//! other in a frame: an event passed to the strip between the two (a key that opens another
//! menu) would leave one title drawn twice or not at all for that frame.
//!
//! [`draw_bar`] leaves the open title out then, since `draw_menus` draws it. The tab is the
//! title's fill carried down to the bar's foot ([`MenuStrip::tab_rect`]). A menu that cannot
//! hang flush under its title (there was no room below and it opened above the bar, or it
//! was pushed sideways off the title) is not joined: the title is drawn on its fill as an
//! unjoined bar draws it, and the menu apart. The tab follows the open menu along the bar,
//! by the pointer or the keys, because it is drawn from what is open on each frame.
//!
//! A frosted look ([`menu::Look::glass`](crate::menu::Look::glass)) frosts the tab with the menu, as one surface: the
//! blurred copy is taken under both before either shadow is drawn.
//!
//! Deliberately not here: a tab for a menu that opens above the bar, a joined submenu, and
//! the tab's motion (a strip does not animate its menus).

use super::{MenuStrip, State};
use crate::gfx::{Face, Painter, Rect};
use crate::menu::parse_access;
use crate::theme::Palette;

impl<T: Clone> MenuStrip<T> {
    /// Draws the open title joined to its menu, as a tab of it (see the
    /// [module](self)); off by default, where the open title stands on its fill and the menu
    /// hangs apart, as every strip has drawn. It changes the drawing only: the layout, the
    /// hits and the keys are the same.
    pub fn joined(mut self, on: bool) -> Self {
        self.joined = on;
        self
    }

    /// [`joined`](Self::joined) on a strip that exists.
    pub fn set_joined(&mut self, on: bool) {
        self.joined = on;
    }

    /// Whether the open title is drawn as a tab of its menu ([`joined`](Self::joined)).
    pub fn is_joined(&self) -> bool {
        self.joined
    }

    /// The tab the title at `index` becomes when its menu is joined to it: the title's fill
    /// ([`title_rect`](Self::title_rect)) carried down to the bar's foot, where the menu
    /// hangs. Of no size before the first layout and past the last title.
    pub fn tab_rect(&self, index: usize) -> Rect {
        let r = self.title_rect(index);
        if r.w <= 0.0 || r.h <= 0.0 {
            return Rect::default();
        }
        Rect::new(r.x, r.y, r.w, (self.bar.bottom() - r.y).max(0.0))
    }

    /// What is drawn under the open menu changed
    /// ([`Menu::under_changed`](crate::menu::Menu::under_changed)): frosted menus take a new
    /// blurred copy at the next [`draw_menus`]. Call it before drawing, whenever the
    /// application's content was drawn anew while a menu is open. Nothing when no menu is
    /// open or the menus are not frosted.
    pub fn under_changed(&mut self) {
        if let Some(c) = &mut self.cascade {
            c.under_changed();
        }
    }
}

/// Draws title `i` of `strip` where it was laid out: on its fill when it is hovered, lit or
/// open (in `accent` with `on_accent` text under high contrast), or, as a `tab`, the text
/// alone in the palette's `text`. The access key is underlined while the underlines show.
fn draw_title<T: Clone>(p: &mut Painter, pal: &Palette, strip: &MenuStrip<T>, i: usize, tab: bool) {
    let Some(menu) = strip.menus.get(i) else {
        return;
    };
    let look = strip.look;
    let r = strip.title_rect(i);
    let lit = strip.lit() == Some(i);
    let strong = lit && strip.high_contrast && !tab;
    if !tab && (lit || strip.hover == Some(i)) {
        let fill = if strong { pal.accent } else { pal.hover };
        if look.radius > 0.0 {
            p.rbox(r, look.radius, fill);
        } else {
            p.fill(r, fill);
        }
    }
    let ink = if strong { pal.on_accent } else { pal.text };
    let parsed = parse_access(&menu.title);
    let x = r.x + look.pad;
    p.text(
        Face::Ui,
        look.text,
        x,
        r.cy(),
        &parsed.text,
        ink,
        f32::INFINITY,
    );
    if let Some(key) = parsed.key.filter(|_| strip.access_visible()) {
        p.underline_range(Face::Ui, look.text, x, r.cy(), &parsed.text, key, ink);
    }
}

/// Draws the titles of `strip` as last laid out ([`MenuStrip::layout`]), cut off at the bar's
/// edges: a rounded fill of the palette's `hover` behind the hovered title, the lit one and
/// the open one, the text in `text`, and the access key underlined while
/// [`MenuStrip::access_visible`] says so. Under [`MenuStrip::set_high_contrast`] the lit or
/// open title is filled with `accent` and written in `on_accent`. No background is drawn. A
/// strip not laid out draws nothing.
///
/// A [joined](MenuStrip::joined) strip leaves the title whose menu is open to [`draw_menus`],
/// which draws it as the menu's tab.
pub fn draw_bar<T: Clone>(p: &mut Painter, pal: &Palette, strip: &MenuStrip<T>) {
    if strip.bar.w <= 0.0 || strip.bar.h <= 0.0 {
        return;
    }
    let old = p.clip(strip.bar);
    for i in 0..strip.menus.len() {
        if strip.joined && strip.state == State::Open(i) {
            continue;
        }
        draw_title(p, pal, strip, i, false);
    }
    p.restore(old);
}

/// Places the open menu of `strip` and its submenus inside `area` and draws them
/// ([`Cascade::draw_in`](crate::submenu::Cascade::draw_in)); nothing when no menu is open. Call it after everything the menu
/// must cover. `area` is the part of the window a menu may use, usually the whole window: a
/// menu that would cross its bottom opens above the bar and one that would cross its right
/// edge lines up with its title's right edge instead.
///
/// Nothing is drawn outside `area`, the menus' shadows included: the draw is clipped to it
/// (within whatever clip the painter already had, which comes back afterwards). With the whole
/// window as `area` that cuts nothing; with a smaller one a shadow that would reach past its
/// edge is cut there. An `area` that is not finite or has no size is not clipped to, and the
/// menus are placed as the cascade places them then.
///
/// A [joined](MenuStrip::joined) strip also draws the open title here, in the bar and so
/// outside `area` when the bar is: as the tab of its menu with the tab's shadow, or on its
/// fill when the menu does not join it (see the [module](self)).
pub fn draw_menus<T: Clone>(p: &mut Painter, pal: &Palette, strip: &mut MenuStrip<T>, area: Rect) {
    let (State::Open(i), true) = (strip.state, strip.joined) else {
        return draw_cascade(p, pal, strip, area);
    };
    let tab = strip.tab_rect(i);
    let bar = strip.bar;
    // A title cut off at the bar's edge cannot be a tab.
    let whole = tab.x >= bar.x - 0.5 && tab.right() <= bar.right() + 0.5;
    let Some(c) = &mut strip.cascade else {
        return;
    };
    c.place_in(p, area);
    // Step 1 (and, for a frosted menu, the copy of what is under tab and menu).
    let joined = whole
        && c.menu_mut(0)
            .is_some_and(|m| m.draw_join_under(p, pal, tab));
    if !joined {
        let old = p.clip(bar);
        draw_title(p, pal, strip, i, false);
        p.restore(old);
        return draw_cascade(p, pal, strip, area);
    }
    // The cascade is taken out while it is drawn, so that the title can be drawn from the
    // strip between the root menu and its submenus.
    let Some(mut c) = strip.cascade.take() else {
        return;
    };
    let outer = cut_to(p, area);
    c.draw_in_with(p, pal, area, Some(tab), |p, root| {
        // Steps 3 and 4, in the bar: outside the menus' area and its clip.
        let inner = outer.map(|outer| {
            let inner = p.clip(area);
            p.restore(outer);
            inner
        });
        root.draw_join_over(p, pal, tab);
        let old = p.clip(bar);
        draw_title(p, pal, strip, i, true);
        p.restore(old);
        if let Some(inner) = inner {
            p.restore(inner);
        }
    });
    if let Some(outer) = outer {
        p.restore(outer);
    }
    strip.cascade = Some(c);
}

/// Clips to `area` when it is one to clip to (finite, with a size), and answers the clip
/// there was.
fn cut_to(p: &mut Painter, area: Rect) -> Option<(i32, i32, i32, i32)> {
    let finite = [area.x, area.y, area.w, area.h]
        .iter()
        .all(|v| v.is_finite());
    (finite && area.w > 0.0 && area.h > 0.0).then(|| p.clip(area))
}

/// The open menu and its submenus, placed in `area` and clipped to it: [`draw_menus`] for a
/// strip that is not joined.
fn draw_cascade<T: Clone>(p: &mut Painter, pal: &Palette, strip: &mut MenuStrip<T>, area: Rect) {
    let Some(c) = &mut strip.cascade else {
        return;
    };
    let outer = cut_to(p, area);
    c.draw_in(p, pal, area);
    if let Some(outer) = outer {
        p.restore(outer);
    }
}

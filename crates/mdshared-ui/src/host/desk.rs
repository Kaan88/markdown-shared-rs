//! The windows that are open: the [`Book`], which knows who owns whom and answers every question
//! of order (which window closes first, who takes no input, who is away with its owner, which
//! window stands for the application), and the [`Desk`], which holds the windows themselves
//! ([`Pane`]) between the calls that work in them.
//!
//! The book is plain data and reads no window, so its rules are tested without one
//! (`desk_tests.rs`). The host (`handler.rs`) writes into it what it sees (a window hidden,
//! minimized, asked to close) and does to the windows what it answers.
//!
//! Deliberately not here: the system's calls (`pane.rs`, `platform/owner.rs`) and the loop.

use std::rc::Rc;
use std::time::Instant;

use winit::window::Window;

use super::config::Inherited;
use super::pane::Pane;
use super::windows::WindowKey;

/// Why a window is out of sight, as far as the windows it owns are concerned.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Away {
    /// It is not (a covered window is not away: it can be uncovered at any moment).
    #[default]
    No,
    /// Minimized. The system takes the windows it owns off the screen with it (Windows).
    Minimized,
    /// Hidden by the application. The host takes the windows it owns off the screen with it.
    Hidden,
}

impl Away {
    /// Whether the windows it owns are off the screen too. A minimized window takes them along
    /// only where the system does that itself (`system`: Windows). Elsewhere they stay where they
    /// are, and so go on: drawn, and taking input.
    pub(super) fn takes_along(self, system: bool) -> bool {
        match self {
            Away::No => false,
            Away::Minimized => system,
            Away::Hidden => true,
        }
    }
}

/// One open window, as the book knows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Entry {
    key: WindowKey,
    owner: Option<WindowKey>,
    modal: bool,
    away: Away,
    closing: bool,
}

/// Which windows are open, in the order they were opened, and how they hang together.
#[derive(Debug, Default)]
pub(super) struct Book {
    entries: Vec<Entry>,
    /// The last key given; they are never given again.
    last: u64,
}

impl Book {
    /// The next key.
    pub(super) fn next_key(&mut self) -> WindowKey {
        self.last += 1;
        WindowKey(self.last)
    }

    /// Notes the window `key` as open. `modal` counts only with an owner.
    pub(super) fn add(&mut self, key: WindowKey, owner: Option<WindowKey>, modal: bool) {
        self.entries.push(Entry {
            key,
            owner,
            modal: modal && owner.is_some(),
            away: Away::No,
            closing: false,
        });
    }

    fn entry(&self, key: WindowKey) -> Option<&Entry> {
        self.entries.iter().find(|e| e.key == key)
    }

    /// Whether `key` is open and not about to close.
    pub(super) fn is_open(&self, key: WindowKey) -> bool {
        self.entry(key).is_some_and(|e| !e.closing)
    }

    /// The open windows, oldest first, without those about to close.
    pub(super) fn keys(&self) -> impl Iterator<Item = WindowKey> + '_ {
        self.entries.iter().filter(|e| !e.closing).map(|e| e.key)
    }

    /// How many windows exist, those about to close included.
    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(super) fn owner(&self, key: WindowKey) -> Option<WindowKey> {
        self.entry(key)?.owner
    }

    /// Asks for `key` to close, and with it every window it owns, however deep: a window does
    /// not outlive its owner. False when it is not open.
    pub(super) fn close(&mut self, key: WindowKey) -> bool {
        if !self.is_open(key) {
            return false;
        }
        for i in 0..self.entries.len() {
            let k = self.entries[i].key;
            if k == key || self.owners(k).any(|o| o == key) {
                self.entries[i].closing = true;
            }
        }
        true
    }

    /// The next window to close: the newest. An owner is open before the windows it owns, so a
    /// dialog goes before the window under it.
    pub(super) fn next_closing(&self) -> Option<WindowKey> {
        self.entries.iter().rev().find(|e| e.closing).map(|e| e.key)
    }

    /// The window is gone.
    pub(super) fn remove(&mut self, key: WindowKey) {
        self.entries.retain(|e| e.key != key);
    }

    /// The owners of `key`, the nearest first.
    fn owners(&self, key: WindowKey) -> impl Iterator<Item = WindowKey> + '_ {
        std::iter::successors(self.owner(key), |k| self.owner(*k))
    }

    /// The nearest owner of `key` that stays open: the window to go on in when `key` closes. The
    /// owners between may be closing with it.
    pub(super) fn heir(&self, key: WindowKey) -> Option<WindowKey> {
        self.owners(key).find(|o| self.is_open(*o))
    }

    /// The nearest owner of `key` that is in sight, for a window that goes off the screen.
    pub(super) fn owner_in_sight(&self, key: WindowKey) -> Option<WindowKey> {
        let seen = |o: &WindowKey| {
            self.entry(*o).is_some_and(|e| e.away == Away::No) && self.owner_away(*o) == Away::No
        };
        self.owners(key).find(seen)
    }

    /// `key` and its owners, the outermost first: the order they are brought back in.
    pub(super) fn chain(&self, key: WindowKey) -> Vec<WindowKey> {
        let mut chain: Vec<WindowKey> = std::iter::once(key).chain(self.owners(key)).collect();
        chain.reverse();
        chain
    }

    /// The outermost owner of `key`, itself when it has none.
    pub(super) fn root(&self, key: WindowKey) -> WindowKey {
        self.owners(key).last().unwrap_or(key)
    }

    /// The modal window in front of `key`: the newest one it owns that is open and that the
    /// application has not hidden (a hidden dialog must not lock the window under it).
    fn modal_over(&self, key: WindowKey) -> Option<WindowKey> {
        self.entries
            .iter()
            .rev()
            .find(|e| e.owner == Some(key) && e.modal && !e.closing && e.away != Away::Hidden)
            .map(|e| e.key)
    }

    /// Whether `key` takes no input now: a modal window of its own is open.
    pub(super) fn blocked(&self, key: WindowKey) -> bool {
        self.modal_over(key).is_some()
    }

    /// The window that answers for `key` when it is asked to come forward: the innermost of the
    /// modal windows over it, or itself.
    pub(super) fn front_of(&self, key: WindowKey) -> WindowKey {
        std::iter::successors(Some(key), |k| self.modal_over(*k))
            .last()
            .unwrap_or(key)
    }

    /// Notes why `key` is out of sight. True when that changed.
    pub(super) fn set_away(&mut self, key: WindowKey, away: Away) -> bool {
        self.entries
            .iter_mut()
            .find(|e| e.key == key)
            .is_some_and(|e| std::mem::replace(&mut e.away, away) != away)
    }

    /// Whether an owner of `key`, at any depth, is out of sight, and how.
    pub(super) fn owner_away(&self, key: WindowKey) -> Away {
        self.owners(key)
            .filter_map(|o| self.entry(o))
            .map(|e| e.away)
            .max()
            .unwrap_or_default()
    }

    /// The window a call to the application as a whole comes with: the oldest that is open,
    /// which is the first one for as long as it is. `None` when none is.
    pub(super) fn app_key(&self) -> Option<WindowKey> {
        self.keys().next()
    }
}

/// The earliest of the windows' next wake-ups: what the loop waits for. `None`: for an event.
pub(super) fn earliest(next: impl IntoIterator<Item = Option<Instant>>) -> Option<Instant> {
    next.into_iter().flatten().min()
}

/// An accessibility adapter whose window is being destroyed. It put a procedure of its own in
/// front of the window's, and others came in front of that one later (`snap`, `handover`): taken
/// off while the window lives, it would cut those out of the chain, and they would never see the
/// window's last message. So it stays until that message has passed.
#[cfg(all(feature = "a11y", windows))]
pub(super) struct Leaving {
    pub(super) id: winit::window::WindowId,
    pub(super) _adapter: accesskit_winit::Adapter,
    /// winit said `Destroyed`, from inside `WM_DESTROY`: the last message comes before the loop's
    /// next turn.
    pub(super) gone: bool,
}

/// What stays on the desk of a window that a call works in, for a call that needs the system's
/// window of it meanwhile (as the owner of one that opens).
struct Out {
    key: WindowKey,
    window: Rc<Window>,
    margin: u32,
    /// Let go of meanwhile ([`Desk::free`]).
    freed: bool,
}

/// A window to bring in front.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Forward {
    pub(super) key: WindowKey,
    /// The application asked: a window it hid is shown. Else a person pressed a blocked window,
    /// which shows nothing the application hid.
    pub(super) show: bool,
}

/// The windows between calls. The one a call works in is taken out for as long as it lasts
/// ([`take`](Desk::take), [`put`](Desk::put)), so that the call can reach the others here.
#[derive(Default)]
pub(super) struct Desk {
    pub(super) book: Book,
    /// By key, so in the order of the book. Boxed: a window is taken out and put back for every
    /// call, and it is large.
    #[allow(clippy::vec_box)]
    panes: Vec<Box<Pane>>,
    /// The window that stands in when none is open, and that a hand-over is published on
    /// ([`Cx::app_window`](super::Cx::app_window)). Never shown, not in the book, made when it is
    /// first needed.
    stand_in: Option<Box<Pane>>,
    /// The windows that are taken out now.
    out: Vec<Out>,
    /// What a window opened while none is open takes over: the first window's app id and
    /// background mode, and the dark mode set last.
    pub(super) kept: Inherited,
    #[cfg(all(feature = "a11y", windows))]
    pub(super) leaving: Vec<Leaving>,
    /// The application asked to end ([`Cx::exit`](super::Cx::exit)).
    pub(super) exit: bool,
    /// The host keeps to one window (GTK beside it).
    pub(super) one_window: bool,
    /// This is the host of `run_gtk`: X11 children are offset by the shadow's margin.
    #[cfg(all(target_os = "linux", feature = "host-gtk"))]
    pub(super) gtk: bool,
    /// The application draws its damage piece by piece.
    pub(super) collect: bool,
    /// The window to bring in front at the end of the call.
    pub(super) forward: Option<Forward>,
    /// The window that was brought back and gets the keyboard once the others hang together with
    /// it again.
    pub(super) raise: Option<WindowKey>,
    /// A window with the keyboard went off the screen, or one that came back with its owner took
    /// it: this one, or the modal window over it, is to have it.
    pub(super) next: Option<WindowKey>,
    /// The window to minimize at the end of the call: the outermost owner of the one that asked.
    pub(super) minimize: Option<WindowKey>,
    /// Closed, and the application not told yet.
    pub(super) closed: std::collections::VecDeque<WindowKey>,
    /// The application was told that its last window closed, and has opened none since.
    pub(super) told_empty: bool,
    /// A window closed or went out of sight: caches that several shared may be let go of now.
    pub(super) fonts_due: bool,
}

impl Desk {
    /// A desk with no window yet. `collect`: the application draws its damage piece by piece.
    pub(super) fn new(collect: bool) -> Desk {
        Desk {
            collect,
            ..Desk::default()
        }
    }

    /// Takes the window `key` out to work in it. `None` when it is not here: closed, or a call
    /// is at work in it already.
    pub(super) fn take(&mut self, key: WindowKey) -> Option<Box<Pane>> {
        let pane = self.part(key)?;
        self.out.push(Out {
            key,
            window: pane.win.window.clone(),
            margin: pane.st.margin,
            freed: false,
        });
        Some(pane)
    }

    /// Takes the window `key` out for good: it closes.
    pub(super) fn part(&mut self, key: WindowKey) -> Option<Box<Pane>> {
        if key == WindowKey::NONE {
            return self.stand_in.take();
        }
        let i = self.panes.iter().position(|p| p.st.key == key)?;
        Some(self.panes.remove(i))
    }

    /// Puts a window back, or a new one in.
    pub(super) fn put(&mut self, mut pane: Box<Pane>) {
        let key = pane.st.key;
        if let Some(i) = self.out.iter().position(|o| o.key == key)
            && self.out.remove(i).freed
        {
            pane.st.blocked = false;
        }
        if key == WindowKey::NONE {
            self.stand_in = Some(pane);
            return;
        }
        let i = self.panes.partition_point(|p| p.st.key < key);
        self.panes.insert(i, pane);
    }

    /// The windows here, oldest first; not the stand-in.
    pub(super) fn panes(&self) -> impl Iterator<Item = &Pane> {
        self.panes.iter().map(|p| &**p)
    }

    /// The window `key`, when it is here.
    pub(super) fn pane(&self, key: WindowKey) -> Option<&Pane> {
        self.panes().find(|p| p.st.key == key)
    }

    pub(super) fn stand_in(&self) -> Option<&Pane> {
        self.stand_in.as_deref()
    }

    /// The system's window of `key` and the shadow's margin around its content, also while a call
    /// works in it; the stand-in's for [`WindowKey::NONE`].
    pub(super) fn window(&self, key: WindowKey) -> Option<(&Window, u32)> {
        let here = if key == WindowKey::NONE {
            self.stand_in()
        } else {
            self.pane(key)
        };
        here.map(|p| (&*p.win.window, p.st.margin)).or_else(|| {
            let out = self.out.iter().find(|o| o.key == key)?;
            Some((&*out.window, out.margin))
        })
    }

    /// Lets go of the window `key` at once, before the modal window over it leaves the screen: a
    /// window with the keyboard that goes while its owner is disabled leaves the keyboard to
    /// another application. The rest is the host's, when it finds that nothing blocks it.
    pub(super) fn free(&mut self, key: WindowKey) {
        #[cfg(windows)]
        if let Some((window, _)) = self.window(key) {
            use winit::platform::windows::WindowExtWindows;
            window.set_enable(true);
        }
        if let Some(out) = self.out.iter_mut().find(|o| o.key == key) {
            out.freed = true;
        } else if let Some(pane) = self.panes.iter_mut().find(|p| p.st.key == key) {
            pane.st.blocked = false;
        }
    }

    /// The application hides or minimizes `key` now: it is not to come back by an earlier wish to
    /// bring it, or a window it owns, in front.
    pub(super) fn stay_away(&mut self, key: WindowKey) {
        let book = &self.book;
        if self
            .forward
            .is_some_and(|f| book.chain(f.key).contains(&key))
        {
            self.forward = None;
        }
    }

    /// Whether another window that shares the font set `fonts` can be seen, so that its caches
    /// are in use.
    pub(super) fn fonts_in_sight(&self, fonts: usize) -> bool {
        self.panes()
            .any(|p| p.st.fonts == fonts && !p.st.vis.gone())
    }
}

#[cfg(test)]
#[path = "desk_tests.rs"]
mod tests;

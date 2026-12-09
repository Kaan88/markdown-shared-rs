//! [`Saver`]: when to capture a window's place while it is used, and whether the value is worth
//! writing.

use std::time::{Duration, Instant};

use winit::window::Window;

use super::{WindowState, capture};

/// How long a window must have been still before its place is captured: [`Saver::new`]'s delay.
/// A drag by the title row or by an edge tells of a change many times a second, and only the
/// place it ends at is worth a write to the settings file.
pub const SAVE_DELAY: Duration = Duration::from_millis(500);

/// The longest delay that is believed; a longer one counts as this.
const MAX_DELAY: Duration = Duration::from_secs(3600);

/// When to capture a window's place, and whether what was captured differs from what is saved.
///
/// The application owns the events, the timer and the settings file. It tells the saver that
/// the window moved, was resized or was maximized ([`changed`](Self::changed), which answers
/// the instant to wake at), and when that instant comes it asks for the value
/// ([`capture`](Self::capture) with the window, or [`settle`](Self::settle) with a state it
/// captured itself) and writes what it is given under a key of its own. Every further change
/// before the instant moves it later, so a drag is captured once, where it ended. When the
/// window closes, [`capture_now`](Self::capture_now) gives a change that was still waiting.
///
/// A value is handed out only when it differs from the one handed out before (or from the one
/// [`with_saved`](Self::with_saved) said is in the settings), so a window that was moved and
/// put back, or a second wake-up, costs no write. No clock is read here: every instant is
/// passed in.
///
/// On the window host:
///
/// ```ignore
/// // App::start: put the saved place back, and tell the saver what is saved.
/// cx.restore_place(&saved);
/// self.place = Saver::new().with_saved(&saved);
/// // App::event:
/// Event::Moved { .. } | Event::Resize { .. } => {
///     let at = self.place.changed(cx.now());
///     cx.timer_at("place", at);
/// }
/// Event::CloseRequested => {
///     if let Some(value) = self.place.capture_now(cx.window()) { /* write it */ }
///     cx.exit();
/// }
/// // App::timer_fired, name "place":
/// if let Some(value) = self.place.capture(cx.now(), cx.window()) { /* write it */ }
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saver {
    delay: Duration,
    /// When the change that is waiting is to be captured; `None` when none waits.
    due: Option<Instant>,
    /// The value last handed out, or the one the application said is saved.
    saved: Option<String>,
}

impl Default for Saver {
    fn default() -> Saver {
        Saver::new()
    }
}

impl Saver {
    /// A saver with nothing waiting, nothing known to be saved and a delay of [`SAVE_DELAY`].
    pub fn new() -> Saver {
        Saver {
            delay: SAVE_DELAY,
            due: None,
            saved: None,
        }
    }

    /// The same with another delay. Zero captures at the next wake-up; one longer than an hour
    /// counts as an hour.
    pub fn with_delay(mut self, delay: Duration) -> Saver {
        self.delay = delay.min(MAX_DELAY);
        self
    }

    /// Tells the saver the value that is in the settings now, so that a capture that gives the
    /// same value again is not handed out. Any text is taken, also one that is not a window's
    /// place: it is only compared.
    pub fn with_saved(mut self, value: &str) -> Saver {
        self.saved = Some(value.to_owned());
        self
    }

    /// The delay a window must have been still for.
    pub fn delay(&self) -> Duration {
        self.delay
    }

    /// The value last handed out, or the one given to [`with_saved`](Self::with_saved); `None`
    /// before either.
    pub fn saved(&self) -> Option<&str> {
        self.saved.as_deref()
    }

    /// The window moved, was resized, maximized or restored at `now`: its place is to be
    /// captured once it has been still for the delay. Answers that instant, to wake at
    /// (`Cx::timer_at`, or `ControlFlow::WaitUntil`); a change that was already waiting is moved
    /// to it.
    pub fn changed(&mut self, now: Instant) -> Instant {
        let due = now.checked_add(self.delay).unwrap_or(now);
        self.due = Some(due);
        due
    }

    /// When the waiting change is to be captured; `None` when nothing waits, so an idle window
    /// asks for no wake-up.
    pub fn deadline(&self) -> Option<Instant> {
        self.due
    }

    /// Whether a change waits and its delay is over at `now`.
    pub fn due(&self, now: Instant) -> bool {
        self.due.is_some_and(|due| due <= now)
    }

    /// The pure half of [`capture`](Self::capture): given the window's `state` as captured at
    /// `now`, answers the settings value to write, if there is one.
    ///
    /// Nothing is answered, and the change goes on waiting, when its delay is not over (or
    /// nothing waits). When it is over the wait ends, and the answer is the state's value
    /// ([`WindowState::to_setting`]) unless it is the value already saved. A `state` of `None`
    /// (the window is minimized, or on Wayland, where it is not told its place) ends the wait
    /// with no answer and keeps the value saved before.
    pub fn settle(&mut self, now: Instant, state: Option<&WindowState>) -> Option<String> {
        if !self.due(now) {
            return None;
        }
        self.flush(state)
    }

    /// The same without waiting, for when the window closes: ends any wait and answers the
    /// state's value unless it is the one already saved (also when no change was waiting, so a
    /// change the application did not tell of is still caught). A `state` of `None` answers
    /// nothing and keeps the value saved before.
    pub fn flush(&mut self, state: Option<&WindowState>) -> Option<String> {
        self.due = None;
        let value = state?.to_setting();
        if self.saved.as_deref() == Some(value.as_str()) {
            return None;
        }
        self.saved = Some(value.clone());
        Some(value)
    }

    /// Captures the place of `window` when a change waits and its delay is over at `now`, and
    /// answers the settings value to write when it differs from the one saved: [`settle`](Self::settle)
    /// with [`capture`](super::capture). The window is not measured before the delay is over.
    /// Call it when the instant [`changed`](Self::changed) answered comes.
    pub fn capture(&mut self, now: Instant, window: &Window) -> Option<String> {
        if !self.due(now) {
            return None;
        }
        self.flush(capture(window).as_ref())
    }

    /// Captures the place of `window` now, whatever waits, and answers the settings value to
    /// write when it differs from the one saved: [`flush`](Self::flush) with
    /// [`capture`](super::capture). For the moment the window closes.
    pub fn capture_now(&mut self, window: &Window) -> Option<String> {
        self.flush(capture(window).as_ref())
    }
}

#[cfg(test)]
#[path = "saver_tests.rs"]
mod tests;

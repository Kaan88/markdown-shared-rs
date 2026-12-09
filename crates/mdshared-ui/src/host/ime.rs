//! The host's opt-in input-method routing. The application owns text focus and caret
//! layout; the host remembers the desired area and tells winit when it changes. This
//! does not edit any field or interpret keys.

use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::Ime;
use winit::window::Window;

use super::Event;
use crate::gfx::Rect;
use crate::textfield::Preedit;

#[derive(Default)]
pub(super) struct InputMethod {
    managed: bool,
    caret: Option<Rect>,
    allowed: Option<bool>,
    sent: Option<(Area, f32)>,
    /// Device px from the surface's corner to the content's (the Linux shadow's margin, see
    /// `margin`): the area is sent moved out by it. 0 everywhere else.
    offset: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Area {
    position: PhysicalPosition<i32>,
    size: PhysicalSize<u32>,
}

impl Area {
    fn from_logical(rect: Rect, scale: f32) -> Option<Self> {
        if !rect.w.is_finite() || !rect.h.is_finite() || rect.w < 0.0 || rect.h < 0.0 {
            return None;
        }
        let scale = f64::from(super::input::clean_scale(f64::from(scale)));
        let axis = |start: f32, len: f32| {
            let near = (f64::from(start) * scale).round();
            let far = ((f64::from(start) + f64::from(len)) * scale)
                .round()
                .max(near + 1.0);
            // Windows adds position and size as signed device pixels. Keep both edges
            // and the difference in range even for an area wholly outside the window.
            (near >= f64::from(i32::MIN)
                && far <= f64::from(i32::MAX)
                && far - near <= f64::from(i32::MAX))
            .then_some((near as i32, (far - near) as u32))
        };
        let (x, w) = axis(rect.x, rect.w)?;
        let (y, h) = axis(rect.y, rect.h)?;
        Some(Self {
            position: PhysicalPosition::new(x, y),
            size: PhysicalSize::new(w, h),
        })
    }
}

impl Area {
    /// The area moved right and down by `offset` device px, saturating.
    fn moved(self, offset: i32) -> Self {
        Self {
            position: PhysicalPosition::new(
                self.position.x.saturating_add(offset),
                self.position.y.saturating_add(offset),
            ),
            size: self.size,
        }
    }
}

impl InputMethod {
    pub(super) fn set_focus(&mut self, caret: Option<Rect>) {
        self.managed = true;
        self.caret = caret;
    }

    pub(super) fn managed(&self) -> bool {
        self.managed
    }

    pub(super) fn allowed(&self) -> bool {
        self.allowed == Some(true)
    }

    /// `allowed` is the permission sent to the OS, not the `Enabled` event it sends back
    /// (on Windows that event announces the start of a composition).
    fn changes(&mut self, scale: f32) -> (Option<bool>, Option<Area>) {
        if !self.managed {
            return (None, None);
        }
        // The app's text focus is independent of OS window focus. Detaching on blur
        // could lose a composition or its final commit on the same text surface.
        let allowed = self.caret.is_some();
        let permission = (self.allowed != Some(allowed)).then_some(allowed);
        self.allowed = Some(allowed);
        let want = self
            .caret
            .and_then(|rect| Area::from_logical(rect, scale))
            .map(|area| (area, scale));
        let area = want.filter(|_| self.sent != want).map(|(area, _)| area);
        self.sent = want;
        (permission, area)
    }

    /// Sends winit what changed. `offset` is the margin between the surface and the content,
    /// device px: the caret area is in content coordinates and winit's in surface coordinates.
    /// A change of offset sends the area again.
    pub(super) fn sync(&mut self, window: &Window, scale: f32, offset: u32) {
        let (permission, area) = self.changes_at(scale, offset);
        if let Some(allowed) = permission {
            window.set_ime_allowed(allowed);
        }
        if let Some(area) = area {
            window.set_ime_cursor_area(area.position, area.size);
        }
    }

    /// [`changes`](Self::changes) in surface coordinates: the area moved out by `offset` device
    /// px, and sent again when the offset changed.
    fn changes_at(&mut self, scale: f32, offset: u32) -> (Option<bool>, Option<Area>) {
        let offset = i32::try_from(offset).unwrap_or(i32::MAX);
        if offset != self.offset {
            self.offset = offset;
            self.sent = None;
        }
        let (permission, area) = self.changes(scale);
        (permission, area.map(|a| a.moved(offset)))
    }

    pub(super) fn event(&mut self, ime: Ime) -> Option<Event> {
        if !self.managed {
            return Some(match ime {
                Ime::Preedit(text, cursor) => Event::Preedit(Preedit::new(text, cursor)),
                Ime::Commit(text) => Event::Text(text),
                Ime::Enabled | Ime::Disabled => Event::Preedit(None),
            });
        }
        let allowed = self.allowed();
        Some(match ime {
            Ime::Enabled if allowed => {
                // The newly opened input method may not have the area sent before it opened.
                self.sent = None;
                Event::ImeEnabled
            }
            Ime::Disabled => Event::ImeDisabled,
            Ime::Preedit(text, cursor) if allowed => Event::Preedit(Preedit::new(text, cursor)),
            Ime::Commit(text) if allowed => Event::Text(text),
            // Ignore text arriving after the application has removed the text focus.
            _ => return None,
        })
    }
}

#[cfg(test)]
#[path = "ime/composer_tests.rs"]
mod composer_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_area_moves_out_by_the_shadow_margin_and_is_sent_again_when_it_changes() {
        let mut ime = InputMethod::default();
        ime.set_focus(Some(Rect::new(11.0, 7.0, 1.0, 13.0)));
        let (_, area) = ime.changes_at(1.0, 0);
        assert_eq!(area.unwrap().position, PhysicalPosition::new(11, 7));
        assert_eq!(ime.changes_at(1.0, 0), (None, None));
        // A margin came (restored from maximized): the same caret, sent again, moved out.
        let (_, area) = ime.changes_at(1.0, 36);
        let area = area.unwrap();
        assert_eq!(area.position, PhysicalPosition::new(47, 43));
        assert_eq!(area.size, PhysicalSize::new(1, 13));
        assert_eq!(ime.changes_at(1.0, 36), (None, None));
        // Absurd offsets saturate instead of wrapping.
        let (_, area) = ime.changes_at(1.0, u32::MAX);
        assert_eq!(
            area.unwrap().position,
            PhysicalPosition::new(i32::MAX, i32::MAX)
        );
    }

    #[test]
    fn an_application_that_does_not_opt_in_keeps_the_legacy_events() {
        let mut ime = InputMethod::default();
        assert!(!ime.managed());
        assert_eq!(ime.changes(1.5), (None, None));
        assert_eq!(ime.event(Ime::Enabled), Some(Event::Preedit(None)));
        assert_eq!(
            ime.event(Ime::Commit("é".into())),
            Some(Event::Text("é".into()))
        );
        assert_eq!(ime.event(Ime::Disabled), Some(Event::Preedit(None)));
    }

    #[test]
    fn the_area_follows_the_logical_caret_and_scale_and_is_sent_again_on_enable() {
        let mut ime = InputMethod::default();
        ime.set_focus(Some(Rect::new(11.0, 7.0, 1.0, 13.0)));
        assert!(ime.managed());
        let (allow, area) = ime.changes(1.0);
        assert_eq!(allow, Some(true));
        let area = area.unwrap();
        assert_eq!(area.position, PhysicalPosition::new(11, 7));
        assert_eq!(area.size, PhysicalSize::new(1, 13));
        assert_eq!(ime.changes(1.0), (None, None));

        let (allow, area) = ime.changes(1.5);
        assert_eq!(allow, None);
        let area = area.unwrap();
        assert_eq!(area.position, PhysicalPosition::new(17, 11));
        assert_eq!(area.size, PhysicalSize::new(1, 19));
        assert_eq!(ime.event(Ime::Enabled), Some(Event::ImeEnabled));
        assert_eq!(ime.changes(1.5), (None, Some(area)));
        ime.set_focus(Some(Rect::new(14.0, 7.0, 1.0, 13.0)));
        let (permission, moved) = ime.changes(1.5);
        assert_eq!(permission, None, "a new editor need not detach IME");
        assert_eq!(moved.unwrap().position, PhysicalPosition::new(21, 11));

        ime.set_focus(None);
        assert_eq!(ime.changes(1.5), (Some(false), None));
        assert_eq!(ime.event(Ime::Commit("late".into())), None);
        assert_eq!(ime.event(Ime::Disabled), Some(Event::ImeDisabled));
    }

    #[test]
    fn unusable_areas_do_not_reach_winit_but_a_zero_width_caret_has_a_pixel() {
        for rect in [
            Rect::new(f32::NAN, 0.0, 1.0, 1.0),
            Rect::new(0.0, f32::INFINITY, 1.0, 1.0),
            Rect::new(0.0, 0.0, -1.0, 1.0),
            Rect::new(2_000_000_000.0, 1.0, 200_000_000.0, 1.0),
        ] {
            assert_eq!(Area::from_logical(rect, 1.0), None);
        }
        let area = Area::from_logical(Rect::new(4.0, 3.0, 0.0, 9.0), f32::NAN).unwrap();
        assert_eq!(area.position, PhysicalPosition::new(4, 3));
        assert_eq!(area.size, PhysicalSize::new(1, 9));
    }

    #[test]
    fn an_allowed_input_method_can_send_preedit_and_commit_without_a_lifecycle_bracket() {
        let mut ime = InputMethod::default();
        ime.set_focus(Some(Rect::new(4.0, 6.0, 1.0, 18.0)));
        assert_eq!(ime.changes(1.0).0, Some(true));
        assert!(matches!(
            ime.event(Ime::Preedit("か".into(), Some((0, 3)))),
            Some(Event::Preedit(Some(_)))
        ));
        // A window blur leaves the app's text focus untouched; syncing it is a no-op.
        assert_eq!(ime.changes(1.0), (None, None));
        assert_eq!(
            ime.event(Ime::Commit("家".into())),
            Some(Event::Text("家".into()))
        );
        assert_eq!(ime.event(Ime::Disabled), Some(Event::ImeDisabled));
        assert_eq!(
            ime.event(Ime::Commit("👩‍💻".into())),
            Some(Event::Text("👩‍💻".into()))
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_process_keys_have_no_text_and_unclaimed_keys_reach_the_field_during_composition() {
        use super::super::KeyPress;
        use super::super::input::key;
        use crate::keys::{KeyName, Mods};
        use crate::textfield::TextField;
        use winit::keyboard::{Key, NamedKey};

        let mut ime = InputMethod::default();
        let mut field = TextField::new();
        let mods = Mods::default();
        ime.set_focus(Some(Rect::new(4.0, 6.0, 1.0, 18.0)));
        ime.changes(1.0);
        let send = |field: &mut TextField, event: Event| match event {
            Event::Key(k) => {
                if let Some(name) = k.name {
                    field.handle_key(&name, k.mods, k.text.as_deref(), false);
                }
            }
            Event::Preedit(p) => {
                field.set_preedit(p);
            }
            Event::Text(s) => assert!(field.commit_ime(&s)),
            other => panic!("unexpected: {other:?}"),
        };

        assert_eq!(ime.event(Ime::Enabled), Some(Event::ImeEnabled));
        let process = key(&Key::Named(NamedKey::Process), mods, None, false);
        assert_eq!(
            process,
            Event::Key(KeyPress {
                name: None,
                mods,
                text: None,
                repeat: false,
            })
        );
        send(&mut field, process.clone());
        send(
            &mut field,
            ime.event(Ime::Preedit("か".into(), Some((3, 3)))).unwrap(),
        );
        send(&mut field, process);
        assert_eq!(field.text(), "");
        assert!(field.preedit().is_some());

        let ctrl = Mods { ctrl: true, ..mods };
        let shortcut = key(&Key::Named(NamedKey::Enter), ctrl, Some("\r"), false);
        assert!(matches!(
            shortcut,
            Event::Key(KeyPress { name: Some(KeyName::Enter), mods, .. }) if mods == ctrl
        ));
        send(
            &mut field,
            key(&Key::Character("x".into()), mods, Some("x"), false),
        );
        assert_eq!(field.text(), "x");
        // The backend sends the clear and commit, not a duplicate keyboard string.
        send(
            &mut field,
            ime.event(Ime::Preedit(String::new(), None)).unwrap(),
        );
        send(&mut field, ime.event(Ime::Commit("家".into())).unwrap());
        assert_eq!(field.text(), "x家");
        // The input method can pass a space through before Disabled, or never send
        // Disabled at all after changing keyboards. Neither stops ordinary typing.
        for (logical, text) in [
            (Key::Named(NamedKey::Space), " "),
            (Key::Character("x".into()), "x"),
        ] {
            send(&mut field, key(&logical, mods, Some(text), false));
        }
        assert_eq!(field.text(), "x家 x");
    }
}

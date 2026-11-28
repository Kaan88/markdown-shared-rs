//! The host's borrowed children: collect placement while painting, apply it once before present.

use std::rc::Rc;

use mdshared_text::image::Image;
use winit::raw_window_handle::RawWindowHandle;
use winit::window::Window;

use crate::child_window::{CaptureSource, Error, Frame, Id, Placement, SetBounds, Visibility};
use crate::gfx::Rect;
use crate::platform::child_window::NativeChild;

struct Child {
    id: Id,
    native: NativeChild,
    adapter: Option<Rc<dyn SetBounds>>,
    frame: Frame,
}

pub(super) struct Children {
    enabled: bool,
    next: u64,
    children: Vec<Child>,
}

impl Children {
    pub(super) fn new(enabled: bool) -> Self {
        Self {
            enabled,
            next: 0,
            children: Vec::new(),
        }
    }

    pub(super) fn register(
        &mut self,
        window: &Window,
        raw: RawWindowHandle,
        adapter: Option<Rc<dyn SetBounds>>,
    ) -> Result<Id, Error> {
        let native = NativeChild::new(window, raw, self.enabled)?;
        if self.children.iter().any(|c| c.native == native) {
            return Err(Error::AlreadyRegistered);
        }
        self.next = self.next.checked_add(1).ok_or(Error::TooManyChildren)?;
        let id = Id(self.next);
        self.children.push(Child {
            id,
            native,
            adapter,
            frame: Frame::default(),
        });
        Ok(id)
    }

    pub(super) fn remove(&mut self, id: Id) -> bool {
        if let Some(i) = self.children.iter().position(|c| c.id == id) {
            self.children.remove(i);
            true
        } else {
            false
        }
    }

    pub(super) fn place(
        &mut self,
        id: Id,
        slot: Rect,
        visibility: Visibility,
    ) -> Result<(), Error> {
        let child = self
            .children
            .iter_mut()
            .find(|c| c.id == id)
            .ok_or(Error::UnknownChild)?;
        child.frame.queue(slot, visibility);
        Ok(())
    }

    pub(super) fn capture(&self, id: Id, source: CaptureSource) -> Result<Image, Error> {
        let child = self
            .children
            .iter()
            .find(|c| c.id == id)
            .ok_or(Error::UnknownChild)?;
        let Some(Placement::Shown(bounds)) = child.frame.applied else {
            return Err(Error::NotShown);
        };
        child.native.capture(bounds, source)
    }

    pub(super) fn rescale(&mut self) {
        for child in &mut self.children {
            child.frame.rescale();
        }
    }

    pub(super) fn apply(&mut self, scale: f32, client: (u32, u32)) {
        for child in &mut self.children {
            if let Some(placement) = child.frame.take_change(scale, client) {
                let was_visible = child.frame.applied.is_some_and(|p| p != Placement::Hidden);
                child.frame.applied = child
                    .native
                    .apply(placement, was_visible, child.adapter.as_deref())
                    .then_some(placement);
            }
        }
    }

    pub(super) fn focus_parent(&self) {
        // A press in the main window did not hit a child. Do not take focus from any other
        // window, and do not call SetFocus at all when the parent already has it.
        self.children.iter().any(|c| c.native.focus_parent());
    }

    pub(super) fn any(&self) -> bool {
        !self.children.is_empty()
    }

    pub(super) fn focused(&self) -> Option<Id> {
        self.children
            .iter()
            .find(|c| c.native.has_focus())
            .map(|c| c.id)
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroIsize;

    use winit::raw_window_handle::{HandleError, HasWindowHandle, Win32WindowHandle, WindowHandle};

    use super::*;

    #[test]
    fn no_live_window_is_needed_to_check_the_opt_in_or_unsupported_backend() {
        struct NoWindow;
        impl HasWindowHandle for NoWindow {
            fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
                Err(HandleError::Unavailable)
            }
        }

        let raw = Win32WindowHandle::new(NonZeroIsize::MIN).into();
        if cfg!(windows) {
            assert_eq!(
                NativeChild::new(&NoWindow, raw, false),
                Err(Error::Disabled)
            );
            assert_eq!(
                NativeChild::new(&NoWindow, raw, true),
                Err(Error::InvalidWindow)
            );
        } else {
            for enabled in [false, true] {
                assert_eq!(
                    NativeChild::new(&NoWindow, raw, enabled),
                    Err(Error::Unsupported)
                );
            }
        }
        let mut children = Children::new(false);
        assert!(!children.remove(Id(1)));
        assert_eq!(
            children.place(Id(1), Rect::default(), Visibility::Hidden),
            Err(Error::UnknownChild)
        );
        assert_eq!(
            children.capture(Id(1), CaptureSource::Child),
            Err(Error::UnknownChild)
        );
        children.rescale();
        children.apply(1.0, (100, 100));
        assert!(!children.any());
        assert!(children.focused().is_none());
        children.focus_parent();
    }
}

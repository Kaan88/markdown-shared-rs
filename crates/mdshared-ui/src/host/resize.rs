//! A size the window took without telling: the pure rule that finds one. winit on Wayland
//! applies `Window::request_inner_size` at once (the next frame is the new size) and sends no
//! `WindowEvent::Resized` for it, so a host that learned the size only from that event kept
//! the old one: the application laid out and drew in the old rectangle while the surface was
//! the new one, and the rest of the window stayed black. The host owns the remembering; it
//! reads the window again and tells the application ([`Event::Resize`](super::Event::Resize))
//! when [`unreported`] says so, before it draws.
//!
//! Deliberately not here: the reading of the window and the event itself (`run.rs`), and any
//! guess at a size the system has not applied yet (X11 and Windows answer a request with a
//! `Resized` of their own, which the host handles as before).

/// Whether the surface, `now` device px, has a size the host has not read: different from
/// `read`, the size it last read, and not zero on either side (a minimized window reports
/// zero, and that comes with a `Resized` of its own).
pub(super) fn unreported(read: (u32, u32), now: (u32, u32)) -> bool {
    now != read && now.0 > 0 && now.1 > 0
}

#[cfg(test)]
mod tests {
    use super::unreported;

    #[test]
    fn the_size_last_read_is_not_news() {
        assert!(!unreported((420, 660), (420, 660)));
    }

    #[test]
    fn a_size_taken_without_an_event_is_news_whichever_way_it_went() {
        assert!(unreported((420, 660), (1120, 740)));
        assert!(unreported((1120, 740), (420, 660)));
        assert!(unreported((420, 660), (421, 660)));
        assert!(unreported((420, 660), (420, 661)));
    }

    #[test]
    fn a_window_with_no_area_is_left_to_its_own_resize() {
        assert!(!unreported((420, 660), (0, 0)));
        assert!(!unreported((420, 660), (0, 660)));
        assert!(!unreported((420, 660), (420, 0)));
    }

    #[test]
    fn the_first_reading_after_nothing_was_read_is_news() {
        assert!(unreported((0, 0), (1, 1)));
        assert!(!unreported((0, 0), (0, 0)));
    }
}

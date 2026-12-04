//! What the accessibility tree needs of a [`Palette`], and the one way to choose a row by its
//! place in the list that an assistive technology can ask for: [`Palette::select`].
//!
//! The first group are `pub(crate)` readers for [`crate::a11y::palette`] (feature `a11y`): the
//! entry at a list position, a group's name, the message row, the footer and the query box's
//! hint. The palette keeps these private, and a public getter for each would be API nobody but the
//! tree uses. Nothing here draws or lays out.
//!
//! Deliberately not here: a method that chooses (the application passes Enter to
//! [`Palette::key`] after `select`, as it does for the arrow keys, so there is one path to
//! [`Outcome::Chosen`](super::Outcome::Chosen)), and anything for the query box's edit menu.

#[cfg(feature = "a11y")]
use super::{Entry, Line};
use super::{Palette, Row};
#[cfg(feature = "a11y")]
use crate::gfx::Rect;

impl Palette {
    /// Moves the selection to the entry at list position `index` and brings it into view at the
    /// next layout, as the arrow keys and a pointer press do, so that [`key`](Self::key) with
    /// Enter then chooses it. For an assistive technology's request for a row
    /// ([`crate::a11y::palette_entry`] names the entry, [`listed_ids`](Self::listed_ids) its
    /// position). Returns true when the entry is one that can be chosen, whether or not it was
    /// the selected one already; false, and nothing changes, for a position past the last entry,
    /// a disabled entry, a heading and a note.
    pub fn select(&mut self, index: usize) -> bool {
        let Some(entry) = self.shown.get(index).map(|s| &self.entries[s.entry]) else {
            return false;
        };
        if !entry.enabled || entry.row != Row::Normal {
            return false;
        }
        self.go(Some(index));
        true
    }

    /// The entry listed at position `index`, or `None` past the last.
    #[cfg(feature = "a11y")]
    pub(crate) fn listed(&self, index: usize) -> Option<&Entry> {
        self.shown.get(index).map(|s| &self.entries[s.entry])
    }

    /// The name of group `g`, as its header shows it; `None` for a group without a name.
    #[cfg(feature = "a11y")]
    pub(crate) fn group_label(&self, g: u8) -> Option<&str> {
        self.group_name(g)
    }

    /// The message row's text and where it was placed (scrolling included), or `None` when the
    /// list has no message row.
    #[cfg(feature = "a11y")]
    pub(crate) fn message_row(&self) -> Option<(String, Rect)> {
        let line = self.lines.iter().find(|p| p.line == Line::Message)?;
        let text = self.message.clone().unwrap_or_else(|| "No matches".into());
        Some((text, self.line_rect(*line)))
    }

    /// The footer's text, as it is drawn at the left, and its rectangle (empty while the list
    /// is).
    #[cfg(feature = "a11y")]
    pub(crate) fn footer_row(&self) -> (String, Rect) {
        let text = self
            .footer_text
            .clone()
            .unwrap_or_else(|| self.footer_count());
        (text, self.footer)
    }

    /// The hint the query box shows while it is empty.
    #[cfg(feature = "a11y")]
    pub(crate) fn hint_text(&self) -> &str {
        &self.placeholder
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Entry, Outcome};
    use super::*;
    use crate::gfx::Rect;
    use crate::keys::KeyName;

    const WIN: Rect = Rect::new(0.0, 0.0, 900.0, 640.0);
    const NONE: crate::keys::Mods = crate::keys::Mods {
        ctrl: false,
        shift: false,
        alt: false,
        control: false,
    };

    fn commands() -> Palette {
        let mut p = Palette::new();
        p.set_entries(vec![
            Entry::heading(100, "Results"),
            Entry::new(1, "Open"),
            Entry::new(2, "Save").enabled(false),
            Entry::new(3, "Close"),
            Entry::note(101, "More results are not shown"),
        ]);
        p.layout(WIN, 40.0);
        p
    }

    #[test]
    fn select_then_enter_chooses_that_entry() {
        let mut p = commands();
        assert_eq!(p.selected_index(), Some(1));
        assert!(p.select(3));
        assert_eq!(p.selected_index(), Some(3));
        assert_eq!(p.key(&KeyName::Enter, NONE, None), Outcome::Chosen(3));
    }

    #[test]
    fn select_on_the_selected_entry_is_true_and_changes_nothing() {
        let mut p = commands();
        assert!(p.select(1));
        assert_eq!(p.selected_index(), Some(1));
        assert_eq!(p.key(&KeyName::Enter, NONE, None), Outcome::Chosen(1));
    }

    #[test]
    fn select_refuses_headings_disabled_entries_notes_and_positions_past_the_end() {
        let mut p = commands();
        assert!(p.select(3));
        for index in [0, 2, 4, 5, 99, usize::MAX] {
            assert!(!p.select(index), "position {index}");
            assert_eq!(p.selected_index(), Some(3));
        }
    }

    #[test]
    fn select_on_an_empty_palette_is_false() {
        let mut p = Palette::new();
        p.layout(WIN, 40.0);
        assert!(!p.select(0));
        assert_eq!(p.selected_index(), None);
    }
}

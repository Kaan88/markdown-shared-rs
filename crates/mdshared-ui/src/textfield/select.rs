//! Selecting a chosen part of a field's text from code, for a caller that opens a field with
//! some of its text already selected (a rename field opens with a file name's stem selected).

use super::TextField;
use std::ops::Range;

impl TextField {
    /// Selects the bytes `range` of the text, with the caret at the range's end, as dragging
    /// from its start to its end would. Each end is brought into the text and back to the
    /// start of the character it falls in, and a range whose end is before its start selects
    /// nothing at its start, so no range panics. An empty range places the caret there with
    /// nothing selected. A preedit is left as it is, and the caret's blink starts again.
    pub fn select_range(&mut self, range: Range<usize>) {
        let start = self.floor_boundary(range.start);
        let end = self.floor_boundary(range.end).max(start);
        let from = (self.anchor, self.caret);
        self.restart = true;
        self.affinity = None;
        self.anchor = start;
        self.caret = end;
        self.seal_if_moved(from);
    }

    fn floor_boundary(&self, at: usize) -> usize {
        let mut at = at.min(self.text.len());
        while !self.text.is_char_boundary(at) {
            at -= 1;
        }
        at
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(text: &str) -> TextField {
        let mut f = TextField::new();
        f.set_text(text);
        f
    }

    #[test]
    fn a_range_is_selected_with_the_caret_at_its_end() {
        let mut f = field("notes.md");
        f.select_range(0..5);
        assert_eq!(f.selected_text(), "notes");
        assert_eq!(f.caret(), (5, 0));
        f.select_range(6..8);
        assert_eq!(f.selected_text(), "md");
    }

    #[test]
    fn an_empty_range_places_the_caret_and_selects_nothing() {
        let mut f = field("notes.md");
        f.select_all();
        f.select_range(3..3);
        assert!(!f.has_selection());
        assert_eq!(f.caret(), (3, 3));
    }

    #[test]
    fn ends_past_the_text_inside_a_character_or_reversed_do_not_panic() {
        let mut f = field("aé日z");
        f.select_range(0..usize::MAX);
        assert_eq!(f.selected_text(), "aé日z");
        // Byte 2 is inside "é" (bytes 1..3) and byte 5 inside "日" (bytes 3..6).
        f.select_range(2..5);
        assert_eq!(f.caret(), (3, 1));
        assert_eq!(f.selected_text(), "é");
        #[allow(clippy::reversed_empty_ranges)]
        f.select_range(4..1);
        assert_eq!(f.caret(), (3, 3));
        let mut empty = TextField::new();
        empty.select_range(2..9);
        assert_eq!(empty.caret(), (0, 0));
    }

    #[test]
    fn typing_replaces_the_selected_range() {
        let mut f = field("notes.md");
        f.select_range(0..5);
        assert!(f.insert("plan"));
        assert_eq!(f.text(), "plan.md");
    }
}

//! The field's clipboard actions. The application owns the popup and passes back its chosen item.

use std::borrow::Cow;

use super::TextField;
use crate::textarea::MenuAction;
use crate::textarea::history::Kind;
use crate::{menu::Item, platform};

/// An item in the single-line field's right-click menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextAction {
    /// Copy the selection, then delete it only if the clipboard accepted it.
    Cut,
    /// Copy the selection, leaving the field unchanged.
    Copy,
    /// Insert clipboard text, replacing any selection. Secret fields take only the first
    /// line, as with keyboard Paste; other fields turn line breaks into spaces.
    Paste,
    /// Select the entire field.
    SelectAll,
}

impl From<ContextAction> for MenuAction {
    /// The [`MenuAction`] of the same name: the four clipboard rows are the same rows in the
    /// text area's menu and in the field's [edit menu](TextField::edit_menu).
    fn from(action: ContextAction) -> MenuAction {
        match action {
            ContextAction::Cut => MenuAction::Cut,
            ContextAction::Copy => MenuAction::Copy,
            ContextAction::Paste => MenuAction::Paste,
            ContextAction::SelectAll => MenuAction::SelectAll,
        }
    }
}

impl MenuAction {
    /// The [`ContextAction`] of the same name: `None` for Undo and Redo, which the closed
    /// [`ContextAction`] has no variant for.
    pub fn context(self) -> Option<ContextAction> {
        match self {
            MenuAction::Cut => Some(ContextAction::Cut),
            MenuAction::Copy => Some(ContextAction::Copy),
            MenuAction::Paste => Some(ContextAction::Paste),
            MenuAction::SelectAll => Some(ContextAction::SelectAll),
            MenuAction::Undo | MenuAction::Redo => None,
        }
    }
}

/// Maximum UTF-8 byte length before cleaning: the first line for keyboard or secret
/// menu Paste, the whole clipboard text for ordinary menu Paste.
pub const MAX_PASTE_BYTES: usize = 64 * 1024;

/// The words of the edit menu, one per [`ContextAction`]: what
/// [`TextField::context_menu_labelled`] and [`FieldInput`](super::FieldInput) put on its rows.
/// [`EditLabels::ENGLISH`] (also the [`Default`]) is the words [`TextField::context_menu`] has
/// always used. The fields are private so that an item added to the menu later (Undo, Delete)
/// can come with a builder method instead of breaking every application that makes one: Undo
/// and Redo came that way, as [`undo_words`](EditLabels::undo_words).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditLabels {
    cut: Cow<'static, str>,
    copy: Cow<'static, str>,
    paste: Cow<'static, str>,
    select_all: Cow<'static, str>,
    undo: Cow<'static, str>,
    redo: Cow<'static, str>,
}

impl EditLabels {
    /// "Cut", "Copy", "Paste", "Select all", and "Undo" and "Redo" for the
    /// [edit menu](TextField::edit_menu).
    pub const ENGLISH: EditLabels = EditLabels {
        cut: Cow::Borrowed("Cut"),
        copy: Cow::Borrowed("Copy"),
        paste: Cow::Borrowed("Paste"),
        select_all: Cow::Borrowed("Select all"),
        undo: Cow::Borrowed("Undo"),
        redo: Cow::Borrowed("Redo"),
    };

    /// The four words in the menu's order: Cut, Copy, Paste, Select all. A word may carry an
    /// access key as `menu::Item` labels do (`"&Kes"`); an empty word is kept as given (the row
    /// is drawn with no label), since a translation table that lacks one is the caller's to fix.
    pub fn new(
        cut: impl Into<Cow<'static, str>>,
        copy: impl Into<Cow<'static, str>>,
        paste: impl Into<Cow<'static, str>>,
        select_all: impl Into<Cow<'static, str>>,
    ) -> EditLabels {
        EditLabels {
            cut: cut.into(),
            copy: copy.into(),
            paste: paste.into(),
            select_all: select_all.into(),
            ..EditLabels::ENGLISH
        }
    }

    /// The same labels with the words of the edit menu's Undo and Redo rows (the menu of
    /// [`TextField::edit_menu_labelled`]). They are "Undo" and "Redo" until this is called,
    /// the words [`TextArea`](crate::textarea::TextArea)'s menu uses. A word may carry an access
    /// key as the others do (`"&Geri al"`); an empty word is kept as given.
    pub fn undo_words(
        mut self,
        undo: impl Into<Cow<'static, str>>,
        redo: impl Into<Cow<'static, str>>,
    ) -> EditLabels {
        self.undo = undo.into();
        self.redo = redo.into();
        self
    }

    /// The words of the Undo and Redo rows, in that order.
    pub fn undo_redo(&self) -> (&str, &str) {
        (&self.undo, &self.redo)
    }

    /// The word for `action`.
    pub fn label(&self, action: ContextAction) -> &str {
        match action {
            ContextAction::Cut => &self.cut,
            ContextAction::Copy => &self.copy,
            ContextAction::Paste => &self.paste,
            ContextAction::SelectAll => &self.select_all,
        }
    }
}

impl Default for EditLabels {
    fn default() -> EditLabels {
        EditLabels::ENGLISH
    }
}

pub(crate) trait Clipboard {
    fn may_have_text(&mut self) -> bool;
    fn read(&mut self, limit: usize) -> Option<String>;
    fn read_protected(&mut self, limit: usize) -> Option<String> {
        self.read(limit)
    }
    fn read_first_line(&mut self, limit: usize, secret: bool) -> Option<String>;
    fn write(&mut self, text: &str) -> bool;
}

pub(crate) struct SystemClipboard;

#[cfg(test)]
thread_local! {
    static PASTE_FIXTURE: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
pub(crate) fn paste_fixture(text: &'static str) -> impl Drop {
    // Exercise callers of the system adapter without reading or writing the desktop clipboard.
    struct Restore(Option<&'static str>);
    impl Drop for Restore {
        fn drop(&mut self) {
            PASTE_FIXTURE.set(self.0);
        }
    }
    Restore(PASTE_FIXTURE.replace(Some(text)))
}

impl Clipboard for SystemClipboard {
    fn may_have_text(&mut self) -> bool {
        #[cfg(test)]
        if PASTE_FIXTURE.get().is_some() {
            return true;
        }
        platform::clipboard_may_have_text()
    }

    fn read(&mut self, limit: usize) -> Option<String> {
        #[cfg(test)]
        if let Some(text) = PASTE_FIXTURE.get() {
            return (text.len() <= limit).then(|| text.to_owned());
        }
        platform::clipboard_text_bounded(limit)
    }

    fn read_protected(&mut self, limit: usize) -> Option<String> {
        #[cfg(test)]
        if let Some(text) = PASTE_FIXTURE.get() {
            return (text.len() <= limit).then(|| text.to_owned());
        }
        platform::clipboard_text_bounded_protected(limit)
    }

    fn read_first_line(&mut self, limit: usize, secret: bool) -> Option<String> {
        #[cfg(test)]
        if let Some(text) = PASTE_FIXTURE.get() {
            return platform::first_clipboard_line(text, limit).map(str::to_owned);
        }
        platform::clipboard_first_line(limit, secret)
    }

    fn write(&mut self, text: &str) -> bool {
        #[cfg(test)]
        assert!(PASTE_FIXTURE.get().is_none(), "unexpected clipboard write");
        platform::set_clipboard_text(text)
    }
}

impl TextField {
    /// The four items for a [`crate::menu::Menu`] or [`crate::submenu::Cascade`]. Call when
    /// opening the menu. Paste is enabled when text is advertised or the platform cannot
    /// cheaply check. The clipboard payload is not read until Paste is chosen.
    /// Secret fields allow Paste but never offer Cut or Copy.
    pub fn context_menu(&self) -> Vec<Item<ContextAction>> {
        self.context_menu_with(&mut SystemClipboard)
    }

    /// [`context_menu`](Self::context_menu) with the items worded by `labels`, for an
    /// application whose interface is not in English. The items, their order and which are
    /// enabled are the same; only the words differ. `context_menu()` is this with
    /// [`EditLabels::ENGLISH`].
    pub fn context_menu_labelled(&self, labels: &EditLabels) -> Vec<Item<ContextAction>> {
        self.context_menu_labelled_with(labels, &mut SystemClipboard)
    }

    /// Applies an item chosen from the menu, checking again that it is allowed. Returns true
    /// when the field was edited, a selection was made, or text was copied successfully.
    /// A failed clipboard write never deletes the selection. As with the keyboard shortcuts,
    /// secret fields accept only the first line on Paste and refuse Cut and Copy so the secret
    /// cannot be exported. Other fields still paste the whole clipboard text, within the cap.
    pub fn apply_context_action(&mut self, action: ContextAction) -> bool {
        self.apply_with(action, &mut SystemClipboard)
    }

    /// The items of the field's edit menu with Undo and Redo, in [`MenuAction`], the text
    /// area's menu type, for a [`crate::menu::Menu`] or [`crate::submenu::Cascade`]: Undo and
    /// Redo, then (after a separator) Cut, Copy, Paste, and (after another) Select all, the
    /// grouping of [`TextArea::context_menu`](crate::textarea::TextArea::context_menu). Call it
    /// when opening the menu. Cut, Copy, Paste and Select all are enabled exactly as
    /// [`context_menu`](Self::context_menu) enables them (a secret field never offers Cut or
    /// Copy). Undo and Redo follow [`can_undo`](Self::can_undo) and
    /// [`can_redo`](Self::can_redo), so they are disabled while the field is secret. No row
    /// carries a shortcut hint.
    ///
    /// A field with undo off ([`has_undo`](Self::has_undo)) has no Undo and Redo rows at all,
    /// not disabled ones: the menu is then the four rows of `context_menu`, with the same
    /// enabling and no separators, under [`MenuAction`]. [`ContextAction`] is closed, so this is
    /// a second menu beside the first, which is unchanged. Pass the chosen item to
    /// [`apply_edit_action`](Self::apply_edit_action).
    pub fn edit_menu(&self) -> Vec<Item<MenuAction>> {
        self.edit_menu_labelled(&EditLabels::ENGLISH)
    }

    /// [`edit_menu`](Self::edit_menu) with the items worded by `labels`, Undo and Redo by
    /// [`EditLabels::undo_words`]. The rows, their order and which are enabled are the same.
    pub fn edit_menu_labelled(&self, labels: &EditLabels) -> Vec<Item<MenuAction>> {
        self.edit_menu_labelled_with(labels, &mut SystemClipboard)
    }

    /// Applies an item chosen from the [edit menu](Self::edit_menu), checking again that it is
    /// allowed. Undo and Redo are [`undo`](Self::undo) and [`redo`](Self::redo); the other four
    /// are exactly [`apply_context_action`](Self::apply_context_action). True when the text
    /// changed, a selection was made or text was copied successfully.
    pub fn apply_edit_action(&mut self, action: MenuAction) -> bool {
        self.edit_with(action, &mut SystemClipboard)
    }

    fn context_menu_with(&self, clipboard: &mut impl Clipboard) -> Vec<Item<ContextAction>> {
        self.context_menu_labelled_with(&EditLabels::ENGLISH, clipboard)
    }

    pub(super) fn context_menu_labelled_with(
        &self,
        labels: &EditLabels,
        clipboard: &mut impl Clipboard,
    ) -> Vec<Item<ContextAction>> {
        // The four rows without Undo and Redo, which carry no separators: the menu as it
        // always was, built by the same code as the edit menu's.
        self.edit_rows(labels, clipboard, false)
            .into_iter()
            .filter_map(|row| {
                Some(Item {
                    id: row.id.context()?,
                    label: row.label,
                    hint: row.hint,
                    icon: row.icon,
                    enabled: row.enabled,
                    checked: row.checked,
                    checkable: row.checkable,
                    separator_before: row.separator_before,
                })
            })
            .collect()
    }

    /// The one place the edit rows are built. With `undo_rows`, Undo and Redo come first and
    /// the rows are grouped as [`TextArea`](crate::textarea::TextArea)'s menu groups them (a
    /// separator before Cut and before Select all); without, the four rows have no separators,
    /// as [`context_menu`](Self::context_menu) always drew them.
    fn edit_rows(
        &self,
        labels: &EditLabels,
        clipboard: &mut impl Clipboard,
        undo_rows: bool,
    ) -> Vec<Item<MenuAction>> {
        use MenuAction::*;
        let can_copy = self.selection_for_export().is_some();
        let can_paste = clipboard.may_have_text();
        let word = |action: ContextAction| labels.label(action).to_owned();
        let mut rows = Vec::with_capacity(6);
        if undo_rows {
            let (undo, redo) = labels.undo_redo();
            rows.push(Item::new(Undo, undo).enabled(self.can_undo()));
            rows.push(Item::new(Redo, redo).enabled(self.can_redo()));
        }
        rows.push(Item::new(Cut, word(ContextAction::Cut)).enabled(can_copy));
        rows.push(Item::new(Copy, word(ContextAction::Copy)).enabled(can_copy));
        rows.push(Item::new(Paste, word(ContextAction::Paste)).enabled(can_paste));
        rows.push(Item::new(SelectAll, word(ContextAction::SelectAll)).enabled(!self.is_empty()));
        if undo_rows {
            rows[2].separator_before = true;
            rows[5].separator_before = true;
        }
        rows
    }

    pub(super) fn edit_menu_labelled_with(
        &self,
        labels: &EditLabels,
        clipboard: &mut impl Clipboard,
    ) -> Vec<Item<MenuAction>> {
        self.edit_rows(labels, clipboard, self.has_undo())
    }

    pub(super) fn edit_with(&mut self, action: MenuAction, clipboard: &mut impl Clipboard) -> bool {
        match action {
            MenuAction::Undo => self.undo(),
            MenuAction::Redo => self.redo(),
            other => other
                .context()
                .is_some_and(|action| self.apply_with(action, clipboard)),
        }
    }

    pub(super) fn apply_with(
        &mut self,
        action: ContextAction,
        clipboard: &mut impl Clipboard,
    ) -> bool {
        use ContextAction::*;
        match action {
            Cut | Copy => {
                self.selection_for_export()
                    .is_some_and(|text| clipboard.write(text))
                    && (action == Copy || self.delete_selection())
            }
            Paste => self.paste_from_menu(clipboard),
            SelectAll if !self.is_empty() => {
                self.select_all();
                true
            }
            _ => false,
        }
    }

    /// The keyboard shortcut and secret menu Paste take the first line of bounded clipboard
    /// text, ending at the first CR or LF. A line that cleans to nothing still replaces a
    /// selection. Only secret fields keep Unicode separators.
    pub(super) fn paste_first_line(&mut self, clipboard: &mut impl Clipboard) -> bool {
        let secret = self.is_secret();
        let protected = self.protects_storage();
        let Some(first) = clipboard.read_first_line(MAX_PASTE_BYTES, protected) else {
            return false;
        };
        let first = super::EditBuffer::new(first, protected);
        self.insert_filtered(&first.text, Kind::Other, !secret)
    }

    fn paste_from_menu(&mut self, clipboard: &mut impl Clipboard) -> bool {
        if self.is_secret() {
            return self.paste_first_line(clipboard);
        }
        if self.protects_storage() {
            let Some(text) = clipboard.read_protected(MAX_PASTE_BYTES) else {
                return false;
            };
            let text = super::EditBuffer::new(text, true);
            if text.text.len() > MAX_PASTE_BYTES {
                return false;
            }
            let clean = super::EditBuffer::new(super::clean(&text.text), true);
            return !clean.text.is_empty() && self.insert_clean(&clean.text, Kind::Other);
        }
        let Some(text) = read_paste(clipboard) else {
            return false;
        };
        let clean = super::clean(&text);
        !clean.is_empty() && self.insert_clean(&clean, Kind::Other)
    }
}

fn read_paste(clipboard: &mut impl Clipboard) -> Option<String> {
    clipboard
        .read(MAX_PASTE_BYTES)
        .filter(|text| text.len() <= MAX_PASTE_BYTES)
}

#[cfg(test)]
mod tests {
    use super::{ContextAction::*, *};

    #[derive(Default)]
    struct Fake {
        text: Option<String>,
        probes: usize,
        reads: usize,
        requested_limit: Option<usize>,
        writes: usize,
        fail_write: bool,
    }

    impl Clipboard for Fake {
        fn may_have_text(&mut self) -> bool {
            self.probes += 1;
            self.text.is_some()
        }

        fn read(&mut self, limit: usize) -> Option<String> {
            self.reads += 1;
            self.requested_limit = Some(limit);
            self.text.clone()
        }

        fn read_first_line(&mut self, limit: usize, _secret: bool) -> Option<String> {
            self.reads += 1;
            self.requested_limit = Some(limit);
            platform::first_clipboard_line(self.text.as_deref()?, limit).map(str::to_owned)
        }

        fn write(&mut self, text: &str) -> bool {
            self.writes += 1;
            if self.fail_write {
                return false;
            }
            self.text = Some(text.to_owned());
            true
        }
    }

    fn enabled(field: &TextField, clipboard: &mut Fake) -> Vec<ContextAction> {
        field
            .context_menu_with(clipboard)
            .into_iter()
            .filter(|item| item.enabled)
            .map(|item| item.id)
            .collect()
    }

    #[test]
    fn menu_rows_follow_selection_and_advertised_clipboard_text() {
        let mut f = TextField::new();
        let mut clipboard = Fake::default();
        assert_eq!(
            f.context_menu_with(&mut clipboard)
                .into_iter()
                .map(|row| (row.id, row.label))
                .collect::<Vec<_>>(),
            vec![
                (Cut, "Cut".to_owned()),
                (Copy, "Copy".to_owned()),
                (Paste, "Paste".to_owned()),
                (SelectAll, "Select all".to_owned()),
            ]
        );
        assert!(enabled(&f, &mut clipboard).is_empty());
        clipboard.text = Some("text".to_owned());
        assert_eq!(enabled(&f, &mut clipboard), [Paste]);
        f.set_text("Jane");
        assert_eq!(enabled(&f, &mut clipboard), [Paste, SelectAll]);
        f.select_all();
        assert_eq!(enabled(&f, &mut clipboard), [Cut, Copy, Paste, SelectAll]);
        for text in [None, Some(""), Some("\0")] {
            clipboard.text = text.map(str::to_owned);
            let rows = enabled(&f, &mut clipboard);
            assert_eq!(rows.contains(&Paste), text.is_some());
            assert!(!f.apply_with(Paste, &mut clipboard));
            assert_eq!(f.selected_text(), "Jane");
        }
    }

    /// The rows exactly as `context_menu_with` built them before labels could be chosen.
    fn old_rows(f: &TextField, clipboard: &mut Fake) -> Vec<Item<ContextAction>> {
        let can_copy = f.selection_for_export().is_some();
        let can_paste = clipboard.may_have_text();
        vec![
            Item::new(Cut, "Cut").enabled(can_copy),
            Item::new(Copy, "Copy").enabled(can_copy),
            Item::new(Paste, "Paste").enabled(can_paste),
            Item::new(SelectAll, "Select all").enabled(!f.is_empty()),
        ]
    }

    fn row_parts(rows: Vec<Item<ContextAction>>) -> Vec<(ContextAction, String, bool, bool)> {
        rows.into_iter()
            .map(|r| (r.id, r.label, r.enabled, r.separator_before))
            .collect()
    }

    #[test]
    fn english_labels_give_the_rows_the_menu_always_had_in_every_state() {
        let states: [(&str, bool, bool, Option<&str>); 5] = [
            ("", false, false, None),
            ("Jane", false, false, Some("x")),
            ("Jane", true, false, None),
            ("Jane", true, false, Some("x")),
            ("hunter2", true, true, Some("x")),
        ];
        for (text, select, secret, clip) in states {
            let mut f = TextField::new();
            f.set_text(text);
            f.set_secret(secret);
            if select {
                f.select_all();
            }
            let mut clipboard = Fake {
                text: clip.map(str::to_owned),
                ..Fake::default()
            };
            let old = row_parts(old_rows(&f, &mut clipboard));
            assert_eq!(row_parts(f.context_menu_with(&mut clipboard)), old);
            assert_eq!(
                row_parts(f.context_menu_labelled_with(&EditLabels::ENGLISH, &mut clipboard)),
                old
            );
        }
    }

    #[test]
    fn other_labels_change_only_the_words() {
        let tr = EditLabels::new("Kes", "Kopyala", "Yapıştır", String::from("Tümünü seç"));
        let mut f = TextField::new();
        f.set_text("kelime");
        f.select_all();
        let mut clipboard = Fake {
            text: Some("x".into()),
            ..Fake::default()
        };
        let english = row_parts(f.context_menu_with(&mut clipboard));
        let turkish = row_parts(f.context_menu_labelled_with(&tr, &mut clipboard));
        let words: Vec<_> = turkish.iter().map(|r| r.1.as_str()).collect();
        assert_eq!(words, ["Kes", "Kopyala", "Yapıştır", "Tümünü seç"]);
        for (e, t) in english.iter().zip(&turkish) {
            assert_eq!((e.0, e.2, e.3), (t.0, t.2, t.3));
        }
        assert_eq!(EditLabels::default(), EditLabels::ENGLISH);
        assert_eq!(tr.label(SelectAll), "Tümünü seç");
        assert_eq!(EditLabels::ENGLISH.label(Paste), "Paste");
        // An empty word is kept, not replaced by English.
        assert_eq!(EditLabels::new("", "", "", "").label(Cut), "");
    }

    #[test]
    fn copy_keeps_selection_cut_waits_for_success_and_paste_replaces_selection() {
        let mut f = TextField::new();
        let mut clipboard = Fake::default();
        f.set_text("é!");
        assert!(!f.apply_with(Cut, &mut clipboard));
        assert!(!f.apply_with(Copy, &mut clipboard));
        assert_eq!(clipboard.writes, 0);
        assert!(f.apply_with(SelectAll, &mut clipboard));
        assert!(f.apply_with(Copy, &mut clipboard));
        assert_eq!(clipboard.text.as_deref(), Some("é!"));
        assert_eq!(f.selected_text(), "é!");
        clipboard.fail_write = true;
        assert!(!f.apply_with(Cut, &mut clipboard));
        assert_eq!(f.selected_text(), "é!");
        clipboard.fail_write = false;
        clipboard.text = None;
        assert!(f.apply_with(Cut, &mut clipboard));
        assert_eq!(clipboard.text.as_deref(), Some("é!"));
        assert!(f.is_empty());
        assert!(!f.apply_with(SelectAll, &mut clipboard));
        f.set_text("replace me");
        f.select_all();
        clipboard.text = Some("new\r\ntext\t!".to_owned());
        assert!(f.apply_with(Paste, &mut clipboard));
        assert_eq!(f.text(), "new text !");
        assert!(!f.has_selection());
    }

    #[test]
    fn a_secret_menu_pastes_without_exporting_the_selection() {
        let mut f = TextField::new();
        let mut clipboard = Fake {
            text: Some("outside".to_owned()),
            ..Fake::default()
        };
        f.set_text("secret");
        f.select_all();
        f.set_secret(true);
        assert_eq!(enabled(&f, &mut clipboard), [Paste, SelectAll]);
        assert_eq!(clipboard.reads, 0);
        for action in [Cut, Copy] {
            assert!(!f.apply_with(action, &mut clipboard));
        }
        assert!(f.has_selection());
        assert_eq!(f.selection_for_export(), None);
        assert!(f.apply_with(Paste, &mut clipboard));
        assert_eq!(f.text(), "outside");
        assert_eq!(
            (clipboard.probes, clipboard.reads, clipboard.writes),
            (1, 1, 0)
        );
        // The public system adapters are safe to call in the secret case as well.
        let _clipboard = paste_fixture(" again\r\nignored");
        assert!(f.context_menu()[2].enabled);
        assert!(f.apply_context_action(Paste));
        assert_eq!(f.text(), "outside again");
    }

    #[test]
    fn menu_only_probes_and_oversized_paste_reads_once_without_editing() {
        let mut f = TextField::new();
        f.set_text("replace");
        f.select_all();
        let mut clipboard = Fake {
            text: Some(format!("x{}", "\x01".repeat(MAX_PASTE_BYTES))),
            ..Fake::default()
        };
        assert!(enabled(&f, &mut clipboard).contains(&Paste));
        assert_eq!((clipboard.probes, clipboard.reads), (1, 0));
        assert!(!f.apply_with(Paste, &mut clipboard));
        assert_eq!(clipboard.reads, 1);
        assert_eq!(clipboard.requested_limit, Some(MAX_PASTE_BYTES));
        assert_eq!(f.selection_for_export(), Some("replace"));
        clipboard.text = Some("x".repeat(MAX_PASTE_BYTES));
        assert!(f.apply_with(Paste, &mut clipboard));
        assert_eq!(clipboard.reads, 2);
        assert_eq!(f.text().len(), MAX_PASTE_BYTES);
    }

    #[test]
    fn keyboard_checks_permission_and_only_legacy_secret_paste_keeps_unicode_separators() {
        use crate::keys::{KeyName, Mods};
        let mut f = TextField::new();
        let mut clipboard = Fake {
            text: Some("a\u{2028}b\u{2029}c".to_owned()),
            ..Fake::default()
        };
        let mods = Mods {
            ctrl: true,
            ..Mods::default()
        };
        let key = KeyName::Char('v');
        f.set_text("kept");
        f.select_all();
        assert_eq!(
            f.handle_key_with(&key, mods, None, false, &mut clipboard),
            Some(false)
        );
        assert_eq!(clipboard.reads, 0);
        assert_eq!(f.text(), "kept");
        f.set_secret(true);
        assert_eq!(
            f.handle_key_with(&key, mods, None, true, &mut clipboard),
            Some(true)
        );
        assert_eq!(clipboard.reads, 1);
        assert_eq!(f.text(), "a\u{2028}b\u{2029}c");
        f.set_secret(false);
        f.set_text("kept");
        f.select_all();
        assert_eq!(
            f.handle_key_with(&key, mods, None, true, &mut clipboard),
            Some(true)
        );
        assert_eq!(f.text(), "a b c");
        f.select_all();
        assert!(f.apply_with(Paste, &mut clipboard));
        assert_eq!(f.text(), "a b c");
        assert_eq!(clipboard.reads, 3);
    }

    #[test]
    fn keyboard_paste_ignores_a_large_tail_but_refuses_a_first_line_over_the_limit() {
        for secret in [false, true] {
            let mut f = TextField::new();
            f.set_secret(secret);
            f.set_text("old");
            f.select_all();
            let mut clipboard = Fake {
                text: Some(format!("key\r{}", "x".repeat(MAX_PASTE_BYTES))),
                ..Fake::default()
            };
            assert_eq!(ctrl(&mut f, 'v', &mut clipboard), Some(true));
            assert_eq!(clipboard.requested_limit, Some(MAX_PASTE_BYTES));
            assert_eq!(f.text(), "key");
            f.set_text("old");
            f.select_all();
            clipboard.text = Some(format!("{}\nignored", "x".repeat(MAX_PASTE_BYTES + 1)));
            assert_eq!(ctrl(&mut f, 'v', &mut clipboard), Some(false));
            assert_eq!(f.selected_text(), "old");
            clipboard.text.as_mut().unwrap().remove(MAX_PASTE_BYTES);
            assert_eq!(ctrl(&mut f, 'v', &mut clipboard), Some(true));
            assert_eq!(f.text().len(), MAX_PASTE_BYTES);
            assert!(!f.has_selection());
        }
    }

    #[test]
    fn secret_keyboard_paste_replaces_the_selection_with_a_cleaned_empty_line() {
        let mut f = TextField::new();
        f.set_secret(true);
        f.set_text("old");
        f.select_all();
        let mut clipboard = Fake {
            text: Some("\x01\x7f\nignored".to_owned()),
            ..Fake::default()
        };
        assert_eq!(ctrl(&mut f, 'v', &mut clipboard), Some(true));
        assert!(f.is_empty());
        assert!(!f.has_selection());
    }

    #[test]
    fn secret_menu_and_keyboard_paste_agree_including_an_empty_first_line() {
        for (text, expected) in [
            ("key\n", "key"),
            ("key\r", "key"),
            ("key\r\nnext", "key"),
            ("\nnext", ""),
        ] {
            let mut clipboard = Fake {
                text: Some(text.to_owned()),
                ..Fake::default()
            };
            for menu in [false, true] {
                let mut f = TextField::new();
                f.set_secret(true);
                f.set_text("old");
                f.select_all();
                let changed = if menu {
                    f.apply_with(Paste, &mut clipboard)
                } else {
                    ctrl(&mut f, 'v', &mut clipboard) == Some(true)
                };
                assert!(changed);
                assert_eq!(f.text(), expected);
                assert!(!f.has_selection());
            }
        }
    }

    #[test]
    fn non_secret_keyboard_paste_replaces_the_selection_with_a_cleaned_empty_first_line() {
        use crate::textfield::EditKey;

        let mut f = TextField::new();
        f.set_text("keep-old");
        for _ in 0..3 {
            f.key(EditKey::Left, false, true);
        }
        assert_eq!(f.selected_text(), "old");
        let mut clipboard = Fake {
            text: Some("\x01\x7f\nignored".to_owned()),
            ..Fake::default()
        };
        assert_eq!(ctrl(&mut f, 'v', &mut clipboard), Some(true));
        assert_eq!(f.text(), "keep-");
        assert!(!f.has_selection());
    }

    #[test]
    fn secret_keyboard_copy_and_cut_leave_the_clipboard_and_selection_alone() {
        let mut f = TextField::new();
        f.set_secret(true);
        f.set_text("secret");
        f.select_all();
        let mut clipboard = Fake {
            text: Some("outside".to_owned()),
            ..Fake::default()
        };
        for key in ['c', 'x'] {
            assert_eq!(ctrl(&mut f, key, &mut clipboard), Some(false));
            assert_eq!(clipboard.writes, 0);
            assert_eq!(clipboard.text.as_deref(), Some("outside"));
            assert_eq!(f.text(), "secret");
            assert_eq!(f.selected_text(), "secret");
        }
    }

    type Parts = Vec<(MenuAction, String, bool, bool)>;

    fn edit_parts(f: &TextField, labels: &EditLabels, clipboard: &mut Fake) -> Parts {
        f.edit_menu_labelled_with(labels, clipboard)
            .into_iter()
            .map(|r| (r.id, r.label, r.enabled, r.separator_before))
            .collect()
    }

    fn typed_field(secret: bool) -> TextField {
        let mut f = TextField::new();
        f.set_undo(true);
        f.insert("Jane");
        f.set_secret(secret);
        f
    }

    #[test]
    fn with_undo_off_the_edit_menu_is_todays_four_rows_under_menu_action() {
        let states: [(&str, bool, bool, Option<&str>); 5] = [
            ("", false, false, None),
            ("Jane", false, false, Some("x")),
            ("Jane", true, false, None),
            ("Jane", true, false, Some("x")),
            ("hunter2", true, true, Some("x")),
        ];
        for (text, select, secret, clip) in states {
            let mut f = TextField::new();
            f.set_text(text);
            f.set_secret(secret);
            if select {
                f.select_all();
            }
            assert!(!f.has_undo());
            let mut clipboard = Fake {
                text: clip.map(str::to_owned),
                ..Fake::default()
            };
            let old: Parts = old_rows(&f, &mut clipboard)
                .into_iter()
                .map(|r| (r.id.into(), r.label, r.enabled, r.separator_before))
                .collect();
            assert_eq!(old.len(), 4);
            assert!(old.iter().all(|r| !r.3), "today's menu has no separators");
            assert_eq!(edit_parts(&f, &EditLabels::ENGLISH, &mut clipboard), old);
        }
    }

    #[test]
    fn with_undo_on_the_edit_menu_has_the_text_areas_six_rows_and_separators() {
        let mut clipboard = Fake::default();
        let f = typed_field(false);
        let rows = edit_parts(&f, &EditLabels::ENGLISH, &mut clipboard);
        let shape: Vec<_> = rows.iter().map(|r| (r.0, r.1.as_str(), r.3)).collect();
        assert_eq!(
            shape,
            [
                (MenuAction::Undo, "Undo", false),
                (MenuAction::Redo, "Redo", false),
                (MenuAction::Cut, "Cut", true),
                (MenuAction::Copy, "Copy", false),
                (MenuAction::Paste, "Paste", false),
                (MenuAction::SelectAll, "Select all", true),
            ]
        );
        // The same ids, words and separators as the text area's own menu.
        let mut area = crate::textarea::TextArea::new();
        area.insert("Jane");
        let theirs: Vec<_> = area
            .context_menu()
            .into_iter()
            .map(|r| (r.id, r.label, r.separator_before))
            .collect();
        let ours: Vec<_> = rows.iter().map(|r| (r.0, r.1.clone(), r.3)).collect();
        assert_eq!(ours, theirs);
        assert!(f.edit_menu().iter().all(|r| r.hint.is_empty()));
    }

    #[test]
    fn edit_menu_enabling_follows_undo_selection_clipboard_and_secrecy() {
        let en = |f: &TextField, clip: Option<&str>| -> Vec<MenuAction> {
            let mut clipboard = Fake {
                text: clip.map(str::to_owned),
                ..Fake::default()
            };
            edit_parts(f, &EditLabels::ENGLISH, &mut clipboard)
                .into_iter()
                .filter(|r| r.2)
                .map(|r| r.0)
                .collect()
        };
        use MenuAction::*;
        // Empty: nothing to undo, select, copy; Paste only when the clipboard has text.
        let mut f = TextField::new();
        f.set_undo(true);
        assert!(en(&f, None).is_empty());
        assert_eq!(en(&f, Some("x")), [Paste]);
        // Typed: Undo and Select all.
        f.insert("Jane");
        assert_eq!(en(&f, None), [Undo, SelectAll]);
        assert_eq!(en(&f, Some("x")), [Undo, Paste, SelectAll]);
        // Selected: Cut and Copy too.
        f.select_all();
        assert_eq!(en(&f, Some("x")), [Undo, Cut, Copy, Paste, SelectAll]);
        // After an undo, Redo is on and Undo is off.
        assert!(f.apply_edit_action(Undo));
        assert_eq!(en(&f, None), [Redo]);
        // Secret: no Undo or Redo (both disabled), no Cut or Copy, Paste and Select all stay.
        let secret = typed_field(true);
        assert_eq!(en(&secret, Some("x")), [Paste, SelectAll]);
        let mut selected = typed_field(true);
        selected.select_all();
        assert_eq!(en(&selected, Some("x")), [Paste, SelectAll]);
        let rows = selected.edit_menu();
        assert_eq!(rows.len(), 6, "disabled, not left out, while undo is on");
    }

    #[test]
    fn apply_edit_action_undoes_redoes_and_otherwise_acts_as_apply_context_action() {
        use MenuAction::*;
        let mut f = TextField::new();
        f.set_undo(true);
        f.insert("abc");
        assert!(f.apply_edit_action(Undo));
        assert_eq!(f.text(), "");
        assert!(!f.apply_edit_action(Undo));
        assert!(f.apply_edit_action(Redo));
        assert_eq!(f.text(), "abc");
        assert!(!f.apply_edit_action(Redo));
        assert!(f.apply_edit_action(SelectAll));
        assert_eq!(f.selected_text(), "abc");
        // Undo and Redo are refused in a secret field and with undo off.
        let mut secret = typed_field(true);
        assert!(!secret.apply_edit_action(Undo) && !secret.apply_edit_action(Redo));
        let mut plain = TextField::new();
        plain.set_text("abc");
        assert!(!plain.apply_edit_action(Undo));
        assert!(plain.apply_edit_action(SelectAll));
        // The four clipboard rows give what apply_with gives.
        let _clipboard = paste_fixture("zz");
        assert!(plain.apply_edit_action(Paste));
        assert_eq!(plain.text(), "zz");
        assert!(!TextField::new().apply_edit_action(Cut));
    }

    #[test]
    fn menu_action_and_context_action_convert_both_ways() {
        for action in [Cut, Copy, Paste, SelectAll] {
            let menu = MenuAction::from(action);
            assert_eq!(menu.context(), Some(action));
            assert_eq!(format!("{menu:?}"), format!("{action:?}"));
        }
        assert_eq!(MenuAction::Undo.context(), None);
        assert_eq!(MenuAction::Redo.context(), None);
    }

    #[test]
    fn undo_words_default_to_english_and_change_only_the_two_rows() {
        assert_eq!(EditLabels::ENGLISH.undo_redo(), ("Undo", "Redo"));
        assert_eq!(EditLabels::default().undo_redo(), ("Undo", "Redo"));
        let four = EditLabels::new("Kes", "Kopyala", "Yapıştır", "Tümünü seç");
        assert_eq!(four.undo_redo(), ("Undo", "Redo"));
        let tr = four.clone().undo_words("Geri al", String::from("Yinele"));
        assert_eq!(tr.undo_redo(), ("Geri al", "Yinele"));
        for action in [Cut, Copy, Paste, SelectAll] {
            assert_eq!(tr.label(action), four.label(action));
        }
        assert_ne!(tr, four);
        assert_eq!(tr.clone(), tr);
        let mut clipboard = Fake::default();
        let words: Vec<_> = edit_parts(&typed_field(false), &tr, &mut clipboard)
            .into_iter()
            .map(|r| r.1)
            .collect();
        assert_eq!(
            words,
            [
                "Geri al",
                "Yinele",
                "Kes",
                "Kopyala",
                "Yapıştır",
                "Tümünü seç"
            ]
        );
        // Words that are not given stay English in the edit menu, and the empty word is kept.
        let rows = typed_field(false).edit_menu_labelled(&EditLabels::ENGLISH.undo_words("", ""));
        assert_eq!((rows[0].label.as_str(), rows[1].label.as_str()), ("", ""));
        // The four-row menu is untouched by the undo words.
        let mut f = TextField::new();
        f.set_text("x");
        assert_eq!(
            row_parts(f.context_menu_labelled_with(&tr, &mut clipboard)).len(),
            4
        );
    }

    fn ctrl(f: &mut TextField, key: char, clipboard: &mut Fake) -> Option<bool> {
        use crate::keys::{KeyName, Mods};
        let mods = Mods {
            ctrl: true,
            ..Mods::default()
        };
        f.handle_key_with(&KeyName::Char(key), mods, None, true, clipboard)
    }
}

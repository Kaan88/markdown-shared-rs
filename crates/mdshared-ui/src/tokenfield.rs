//! A token field: a text field with chips (tokens) before its text, such as the recipients of
//! a message in an address field. The person types an address, Enter (or the caller's own
//! choice from a suggestion list) turns it into a token, and the tokens wrap onto more rows as
//! they fill the width.
//!
//! The field owns its tokens' labels, the text being typed (a [`TextField`]) and which of the
//! two has the keyboard inside the field: the text caret, or one token. Each token can take the
//! keyboard. The caller owns the field's own place in the focus order (register the whole field
//! as one Tab stop in [`crate::focus::Focus`]), the events, the clipboard, the pointer's drag in
//! the text, and what a token means: it decides whether typed text may become a token and acts
//! on a removal.
//!
//! The keys, given to [`TokenField::key`] while the field has the focus:
//!
//! * In the text, with the caret at the very start and nothing selected, Left and Backspace
//!   put the keyboard on the last token. Every other editing key goes to the text.
//! * On a token, Left and Right move to the token before or after it; Right from the last
//!   token returns to the text with the caret at its start. Home goes to the first token and
//!   End to the end of the text. Backspace and Delete remove the token and return the keyboard
//!   to the text, so Backspace twice at the start of the text removes the last token. Escape
//!   returns to the text. A key that types, or an editing shortcut, returns to the text with
//!   the caret at the end and does there what it would have done.
//! * Only Control and Alt stop a key from moving; Shift is ignored on a token and keeps a
//!   Shift+Left at the start of the text in the text. Ctrl+Backspace and Ctrl+Delete on a
//!   token remove it as the plain keys do. A key that neither moves nor edits (an application
//!   shortcut) is [`Outcome::Unused`] and changes nothing.
//! * Enter with text that is not blank is [`Outcome::Submit`]: the caller checks the text and
//!   calls [`TokenField::commit`] to make it a token. Tab, Up, Down, the page keys, Enter on
//!   an empty text and function keys are [`Outcome::Unused`], so a suggestion list or the
//!   dialog can take them.
//!
//! Tokens are drawn as the kit's `.token`: a pill [`TOKEN_H`] high in the hover fill with a
//! line edge; the one with the keyboard takes the selected row's fill (`on`) and an accent
//! edge, which is its focus mark. A field built [`TokenField::removable`] gives each token a
//! remove button, a [`crate::controls::chip::Chip`]'s, which the pointer can press.
//!
//! Splitting the keys with [`crate::textfield::FieldInput`]: while its edit menu is open
//! (`menu_open`), give keys to `FieldInput::key` only; otherwise give them to
//! [`TokenField::key`] only, never to both. Give the input method's text and preedit to
//! [`TokenField::commit_ime`] and [`TokenField::set_preedit`]. Under the `host` feature do not
//! let `FieldInput::event` take the field's key or IME events; give it pointer events only.
//! [`draw`] returns the caret's rectangle for `Cx::set_ime_focus`.
//!
//! Laying out needs the painter to measure labels ([`TokenField::layout`]); the arithmetic is
//! [`layout_widths`], a pure function. The [`Layout`] is made afresh each frame from the
//! rectangle, so nothing is remembered across a resize, and the same value answers hits and
//! draws.
//!
//! Deliberately not here: the suggestion list ([`crate::combo::ComboBox`] owns a text of its own,
//! so it does not wrap this field; open a [`crate::dropdown`] or [`crate::menu::Menu`] under
//! [`Layout::text`] while there is text, and give it Up, Down and
//! Enter before this field); splitting pasted or typed text on commas (the caller can look at
//! [`TokenField::text`] after each edit and commit); checking that a token is a valid address;
//! avatars, warning colours or other per-token looks; dragging tokens; selecting several
//! tokens at once; copying tokens to the clipboard; the error band of
//! [`crate::controls::field`]; motion; and the accessibility nodes, which the application
//! builds from [`TokenField::tokens`] and [`TokenField::focused_token`].
//!
//! The sheet is `cargo test -p mdshared-ui tokenfield_sheet -- --ignored`, which writes
//! `target/specimen/tokenfield.png` and `tokenfield-150.png`.

use crate::controls::chip::{self, Chip};
use crate::controls::field;
use crate::gfx::{Face, Painter, Rect, mix};
use crate::glyph;
use crate::keys::{KeyName, Mods};
use crate::textfield::{EditKey, FieldArea, FieldColors, FieldHit, Preedit, TextField};
use crate::theme::Palette;

/// The height of a token, in logical px.
pub const TOKEN_H: f32 = 24.0;
/// The space between two tokens, and between rows of them.
pub const GAP: f32 = 4.0;
/// The space between the field's edge and its tokens at the top and bottom.
pub const PAD_Y: f32 = 4.0;
/// The space between the field's edge and its tokens or text at the left and right.
pub const PAD_X: f32 = 8.0;
/// The least width the text is given after the last token; with less, it starts a new row.
pub const MIN_TEXT: f32 = 60.0;
/// The size of a token's label.
pub const TOKEN_TEXT: f32 = 12.0;
/// The space either side of a token's label.
pub const TOKEN_PAD: f32 = 8.0;

/// Where the keyboard is inside the field.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum At {
    #[default]
    Text,
    Token(usize),
}

/// What a key did.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Outcome {
    /// Not a key of the field's; the caller's to use.
    Unused,
    /// The key went to the text: `true` when the text changed.
    Edited(bool),
    /// The keyboard moved between the text and the tokens, or between tokens.
    Moved,
    /// The token at this index, with this label, was removed.
    Removed(usize, String),
    /// Enter with text that is not blank: the caller may [`TokenField::commit`] it.
    Submit,
}

/// What a point of the field is over.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    /// A token's remove button.
    Remove(usize),
    /// A token's body.
    Token(usize),
    /// The rest of the field: the text and the padding around it.
    Text,
    /// Outside the field.
    Nothing,
}

/// The tokens, the text and which of them has the keyboard.
#[derive(Clone, Debug, Default)]
pub struct TokenField {
    tokens: Vec<Chip>,
    field: TextField,
    at: At,
    removable: bool,
    placeholder: String,
}

/// Where everything of a field is, for one rectangle.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    /// Each token's rectangle, in order.
    pub tokens: Vec<Rect>,
    /// Where the text is drawn and typed, after the last token or on a row of its own.
    pub text: Rect,
    /// The height the field needs for these tokens at this width. Draw it this high.
    pub height: f32,
}

impl Layout {
    /// What the point is over: a token's remove button (when the field is removable), a token,
    /// the rest of the field within `frame`, or nothing. NaN is nothing.
    pub fn hit(&self, tf: &TokenField, frame: Rect, x: f32, y: f32) -> Hit {
        for (i, (r, c)) in self.tokens.iter().zip(&tf.tokens).enumerate() {
            if c.remove_rect(*r).is_some_and(|b| b.contains(x, y)) {
                return Hit::Remove(i);
            }
            if r.contains(x, y) {
                return Hit::Token(i);
            }
        }
        if frame.contains(x, y) {
            Hit::Text
        } else {
            Hit::Nothing
        }
    }

    /// The frame and text geometry for [`crate::textfield::FieldInput`]. Give it only presses
    /// that [`TokenField::press`] answered with [`Hit::Text`].
    pub fn input_area(&self, frame: Rect, scale: f32) -> FieldArea {
        let ok = [frame.x, frame.y, frame.w, frame.h]
            .iter()
            .all(|v| v.is_finite());
        let frame = if ok { frame } else { Rect::default() };
        FieldArea::new(
            frame,
            FieldHit {
                area: self.text,
                face: Face::Ui,
                size: field::TEXT,
                scale,
            },
        )
    }
}

/// Lays tokens of these widths out in `r`: left to right from [`PAD_X`], [`GAP`] apart,
/// wrapping onto a new row when one does not fit, each row [`TOKEN_H`] high and [`GAP`] below
/// the last. A token wider than the row is cut to it. The text takes the rest of the last row,
/// or a row of its own when less than [`MIN_TEXT`] is left. The height is [`field::HEIGHT`]
/// for one row and grows by `TOKEN_H + GAP` a row; `r.h` is not read. A width that is not a
/// positive finite number counts as zero; a rectangle that is not finite gives an empty layout.
pub fn layout_widths(widths: &[f32], r: Rect) -> Layout {
    if ![r.x, r.y, r.w].iter().all(|v| v.is_finite()) {
        return Layout::default();
    }
    let left = r.x + PAD_X;
    let room = (r.w - 2.0 * PAD_X).max(0.0);
    let right = left + room;
    let row_y = |row: usize| r.y + PAD_Y + row as f32 * (TOKEN_H + GAP);
    let mut row = 0;
    let mut x = left;
    let mut tokens = Vec::with_capacity(widths.len());
    for &w in widths {
        let w = if w.is_finite() {
            w.clamp(0.0, room)
        } else {
            0.0
        };
        if x > left && x + w > right {
            row += 1;
            x = left;
        }
        tokens.push(Rect::new(x, row_y(row), w, TOKEN_H));
        x += w + GAP;
    }
    if x > left && right - x < MIN_TEXT {
        row += 1;
        x = left;
    }
    let text = Rect::new(x, row_y(row), (right - x).max(0.0), TOKEN_H);
    Layout {
        tokens,
        text,
        height: 2.0 * PAD_Y + (row + 1) as f32 * TOKEN_H + row as f32 * GAP,
    }
}

/// Lets go of a press the window lost: [`cancel_press`](Self::cancel_press).
impl crate::press::LetGo for TokenField {
    fn let_go(&mut self) -> bool {
        self.cancel_press()
    }
}

impl TokenField {
    /// An empty field with the keyboard on its text.
    pub fn new() -> TokenField {
        TokenField::default()
    }

    /// Gives every token, present and future, a remove button the pointer can press.
    pub fn removable(mut self) -> TokenField {
        self.removable = true;
        self.tokens = self
            .tokens
            .into_iter()
            .map(|c| Chip::new(c.label()).removable())
            .collect();
        self
    }

    /// Text shown in the text's place while there is no token and no text.
    pub fn with_placeholder(mut self, text: impl Into<String>) -> TokenField {
        self.placeholder = text.into();
        self
    }

    /// Adds a token with `label` at the end. A label that is empty once trimmed is refused
    /// (`false`); the label is kept trimmed.
    pub fn push(&mut self, label: &str) -> bool {
        let label = label.trim();
        if label.is_empty() {
            return false;
        }
        let chip = Chip::new(label);
        self.tokens.push(if self.removable {
            chip.removable()
        } else {
            chip
        });
        true
    }

    /// Removes the token at `i` and gives back its label; `None` when there is no such token.
    /// The keyboard stays on the token it was on, or goes to the text if it was on this one.
    pub fn remove(&mut self, i: usize) -> Option<String> {
        if i >= self.tokens.len() {
            return None;
        }
        let label = self.tokens.remove(i).label().to_string();
        self.at = match self.at {
            At::Token(j) if j == i => At::Text,
            At::Token(j) if j > i => At::Token(j - 1),
            at => at,
        };
        Some(label)
    }

    /// The tokens' labels, in order.
    pub fn tokens(&self) -> impl ExactSizeIterator<Item = &str> {
        self.tokens.iter().map(Chip::label)
    }

    /// The token with the keyboard, or `None` while the text has it.
    pub fn focused_token(&self) -> Option<usize> {
        match self.at {
            At::Token(i) => Some(i),
            At::Text => None,
        }
    }

    /// Puts the keyboard on token `i`; `false` (and no change) when there is no such token.
    pub fn focus_token(&mut self, i: usize) -> bool {
        let ok = i < self.tokens.len();
        if ok {
            self.at = At::Token(i);
        }
        ok
    }

    /// Puts the keyboard on the text, leaving its caret where it was.
    pub fn focus_text(&mut self) {
        self.at = At::Text;
    }

    /// The text being typed.
    pub fn text(&self) -> &str {
        self.field.text()
    }

    /// The text field, for reading its caret.
    pub fn field(&self) -> &TextField {
        &self.field
    }

    /// The text field, for [`crate::textfield::FieldInput`], the edit menu and the blink.
    pub fn field_mut(&mut self) -> &mut TextField {
        &mut self.field
    }

    /// The placeholder, empty when there is none.
    pub fn placeholder(&self) -> &str {
        &self.placeholder
    }

    /// Makes the text a token and empties the text, keeping the keyboard on it. `false` (and
    /// nothing changed) when the text is blank.
    pub fn commit(&mut self) -> bool {
        let text = self.field.text().to_string();
        if !self.push(&text) {
            return false;
        }
        self.field.clear();
        self.at = At::Text;
        true
    }

    /// Text an input method committed (winit's `Ime::Commit`). On a token it returns the
    /// keyboard to the text with the caret at the end first, as a typed key does. Returns
    /// whether the text changed. Give committed text here, not to `FieldInput::text`.
    pub fn commit_ime(&mut self, text: &str) -> bool {
        self.leave_token();
        self.field.commit_ime(text)
    }

    /// What an input method is composing (winit's `Ime::Preedit`), or `None` to drop it. A
    /// composition that starts on a token returns the keyboard to the text first. Returns
    /// whether anything changed. Give preedits here, not to `FieldInput::preedit`.
    pub fn set_preedit(&mut self, preedit: Option<Preedit>) -> bool {
        if preedit.is_some() {
            self.leave_token();
        }
        self.field.set_preedit(preedit)
    }

    fn leave_token(&mut self) {
        if self.at != At::Text {
            self.at = At::Text;
            self.field.key(EditKey::End, false, false);
        }
    }

    /// Lays the field out in `r`, measuring the labels with `p`. See [`layout_widths`].
    pub fn layout(&self, p: &mut Painter, r: Rect) -> Layout {
        let widths: Vec<f32> = self.tokens.iter().map(|c| self.token_width(p, c)).collect();
        layout_widths(&widths, r)
    }

    fn token_width(&self, p: &mut Painter, c: &Chip) -> f32 {
        (p.measure(Face::Ui, TOKEN_TEXT, c.label()) + 2.0 * TOKEN_PAD).ceil()
            + if self.removable { chip::REMOVE_W } else { 0.0 }
    }

    /// A primary press at `(x, y)`, with `layout` and `frame` of this frame. A press on a
    /// token's body puts the keyboard on it; one on its remove button holds that button until
    /// [`Self::release`]; one anywhere else in the frame puts the keyboard on the text, and the
    /// caller then gives the press to its [`crate::textfield::FieldInput`]. Returns what was hit.
    pub fn press(&mut self, layout: &Layout, frame: Rect, x: f32, y: f32) -> Hit {
        let hit = layout.hit(self, frame, x, y);
        match hit {
            Hit::Remove(i) => {
                self.tokens[i].press(layout.tokens[i], x, y);
            }
            Hit::Token(i) => self.at = At::Token(i),
            Hit::Text => self.at = At::Text,
            Hit::Nothing => {}
        }
        hit
    }

    /// The button-up after a press. When it lets go of a held remove button still under the
    /// pointer, that token is removed and returned as [`Outcome::Removed`]; otherwise
    /// [`Outcome::Unused`], and any hold is dropped.
    pub fn release(&mut self, layout: &Layout, x: f32, y: f32) -> Outcome {
        let mut removed = None;
        for (i, c) in self.tokens.iter_mut().enumerate() {
            let r = layout.tokens.get(i).copied().unwrap_or_default();
            if c.release(r, x, y) && removed.is_none() {
                removed = Some(i);
            }
        }
        match removed.and_then(|i| self.remove(i).map(|l| (i, l))) {
            Some((i, label)) => Outcome::Removed(i, label),
            None => Outcome::Unused,
        }
    }

    /// Drops a held remove button without removing anything, for example when the window
    /// loses the pointer. Returns whether one was held.
    ///
    /// One call lets go of every such widget: this is the widget's
    /// [`press::LetGo`](crate::press::LetGo), for the list an application gives
    /// [`press::let_go_all`](crate::press::let_go_all) on a lost press, a lost keyboard and a
    /// change of scale.
    pub fn cancel_press(&mut self) -> bool {
        let mut any = false;
        for c in &mut self.tokens {
            any |= c.held();
            c.cancel();
        }
        any
    }

    /// Whether the remove button of token `i` is held.
    pub fn remove_held(&self, i: usize) -> bool {
        self.tokens.get(i).is_some_and(Chip::held)
    }

    /// A key while the field has the focus; `typed` is the text the key event produced and
    /// `clipboard` lets the editing shortcuts use the clipboard, as for
    /// [`TextField::handle_key`]. See the module doc for what each key does.
    pub fn key(
        &mut self,
        key: &KeyName,
        mods: Mods,
        typed: Option<&str>,
        clipboard: bool,
    ) -> Outcome {
        let plain = !mods.ctrl && !mods.alt && !mods.control;
        if let At::Token(i) = self.at {
            if i >= self.tokens.len() {
                self.at = At::Text;
                return self.key(key, mods, typed, clipboard);
            }
            match key {
                KeyName::Left if plain => {
                    if i == 0 {
                        return Outcome::Edited(false);
                    }
                    self.at = At::Token(i - 1);
                    return Outcome::Moved;
                }
                KeyName::Right if plain => {
                    if i + 1 < self.tokens.len() {
                        self.at = At::Token(i + 1);
                    } else {
                        self.at = At::Text;
                        self.field.key(EditKey::Home, false, false);
                    }
                    return Outcome::Moved;
                }
                KeyName::Home if plain => {
                    self.at = At::Token(0);
                    return Outcome::Moved;
                }
                KeyName::End if plain => {
                    self.at = At::Text;
                    self.field.key(EditKey::End, false, false);
                    return Outcome::Moved;
                }
                KeyName::Backspace | KeyName::Delete => {
                    let label = self.remove(i).unwrap_or_default();
                    self.at = At::Text;
                    return Outcome::Removed(i, label);
                }
                KeyName::Escape if plain => {
                    self.at = At::Text;
                    return Outcome::Moved;
                }
                KeyName::Enter
                | KeyName::Tab
                | KeyName::Up
                | KeyName::Down
                | KeyName::PageUp
                | KeyName::PageDown
                | KeyName::Escape
                | KeyName::F(_) => return Outcome::Unused,
                _ => {
                    // Try the key in the text; a key the text does not take (an application
                    // shortcut) leaves everything as it was and goes back to the caller.
                    let saved = self.field.clone();
                    self.at = At::Text;
                    self.field.key(EditKey::End, false, false);
                    return match self.text_key(key, mods, typed, clipboard) {
                        Outcome::Unused => {
                            self.field = saved;
                            self.at = At::Token(i);
                            Outcome::Unused
                        }
                        o => o,
                    };
                }
            }
        }
        let at_start = self.field.caret() == (0, 0) && self.field.preedit().is_none();
        if plain
            && !mods.shift
            && at_start
            && !self.tokens.is_empty()
            && matches!(key, KeyName::Left | KeyName::Backspace)
        {
            self.at = At::Token(self.tokens.len() - 1);
            return Outcome::Moved;
        }
        self.text_key(key, mods, typed, clipboard)
    }

    fn text_key(
        &mut self,
        key: &KeyName,
        mods: Mods,
        typed: Option<&str>,
        clipboard: bool,
    ) -> Outcome {
        if *key == KeyName::Enter && !mods.ctrl && !mods.alt && !mods.control {
            return if self.field.text().trim().is_empty() || self.field.preedit().is_some() {
                Outcome::Unused
            } else {
                Outcome::Submit
            };
        }
        match self.field.handle_key(key, mods, typed, clipboard) {
            Some(changed) => Outcome::Edited(changed),
            None => Outcome::Unused,
        }
    }
}

/// How a token field is drawn just now, from the caller's own state.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Look {
    /// The field has the keyboard: the frame takes the accent as [`field::draw`]'s does, and
    /// the token with the keyboard (if any) is drawn selected; otherwise the text's caret shows.
    pub focused: bool,
    /// It cannot be used: the frame is the palette's line, labels and text are faint, nothing
    /// is drawn selected and no caret shows.
    pub disabled: bool,
    /// The pointer is over this token's remove button.
    pub hovered_remove: Option<usize>,
    /// No frame: only the tokens and the text, for a row that draws its own (the kit's compose
    /// header, a row with a line under it).
    pub bare: bool,
    /// The palette is a high-contrast one; see [`field::Look::high_contrast`].
    pub high_contrast: bool,
}

/// Draws the field in `frame` with `layout` (made for the same `frame`): the frame unless
/// [`Look::bare`], the tokens, and the text (or the placeholder while there is neither a token
/// nor text). `caret_on` is [`TextField::draw`]'s. Changes nothing but the text's scroll.
/// Returns the caret's rectangle while the text has the keyboard (for `Cx::set_ime_focus`, as
/// [`TextField::draw_with_caret`] gives it), else `None`. Draws nothing in a rectangle that is
/// not finite or has no area.
pub fn draw(
    p: &mut Painter,
    pal: &Palette,
    frame: Rect,
    tf: &mut TokenField,
    layout: &Layout,
    look: Look,
    caret_on: bool,
) -> Option<Rect> {
    let sane = [frame.x, frame.y, frame.w, frame.h]
        .iter()
        .all(|v| v.is_finite())
        && frame.w > 0.0
        && frame.h > 0.0;
    if !sane {
        return None;
    }
    let hc = crate::controls::button::high_contrast(pal, look.high_contrast);
    let live = look.focused && !look.disabled;
    if !look.bare {
        let edge = if look.disabled || (hc && !live) {
            pal.line
        } else if live {
            pal.accent
        } else {
            crate::tokens::legible(mix(pal.line, pal.text, 0.3), pal.field, 3.0)
        };
        p.frame(frame, field::RADIUS, pal.field, edge);
        if live {
            field::focus_glow(p, frame, edge, hc);
        }
    }
    let clip = p.clip(frame);
    let ink = if look.disabled { pal.faint } else { pal.text };
    for (i, (r, c)) in layout.tokens.iter().zip(&tf.tokens).enumerate() {
        if r.w <= 0.0 {
            continue;
        }
        let selected = live && tf.at == At::Token(i);
        let (fill, edge) = if selected {
            (pal.on, pal.accent)
        } else {
            (pal.hover, pal.line)
        };
        p.frame(*r, r.h / 2.0, fill, edge);
        let remove = c.remove_rect(*r);
        let right = remove.map_or(r.right() - TOKEN_PAD, |b| b.x);
        p.text(
            Face::Ui,
            TOKEN_TEXT,
            r.x + TOKEN_PAD,
            r.cy(),
            c.label(),
            ink,
            (right - r.x - TOKEN_PAD).max(0.0),
        );
        if let Some(b) = remove {
            let hovered = look.hovered_remove == Some(i) && !look.disabled;
            if hovered {
                let fill = if c.held() { pal.press } else { pal.hover };
                p.rbox(b.inset(2.0), (b.h - 4.0) / 2.0, mix(fill, pal.text, 0.08));
            }
            let x_ink = if hovered { pal.text } else { pal.muted };
            p.icon(
                glyph::CLOSE,
                10.0,
                b.cx(),
                b.cy(),
                if look.disabled { pal.faint } else { x_ink },
            );
        }
    }
    let colors = FieldColors {
        text: ink,
        placeholder: if look.disabled { pal.faint } else { pal.muted },
        selection: pal.selection,
        caret: ink,
    };
    let placeholder = if tf.tokens.is_empty() {
        tf.placeholder.clone()
    } else {
        String::new()
    };
    let text_focused = live && tf.at == At::Text;
    let caret = tf.field.draw_with_caret(
        p,
        layout.text,
        Face::Ui,
        field::TEXT,
        &colors,
        &placeholder,
        text_focused,
        caret_on,
    );
    p.restore(clip);
    text_focused.then_some(caret)
}

#[cfg(test)]
#[path = "tokenfield_tests.rs"]
mod tests;

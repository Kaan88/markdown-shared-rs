//! Whether a name can be the name of a file or a folder, and which part of a name a rename
//! field selects first. Pure functions of the text: nothing here looks at a disk, and the
//! platform whose rules are asked for is an argument, so the rules of every platform are
//! tested on every platform.

use std::ops::Range;

/// The longest name, in the platform's own units: UTF-16 units on Windows, bytes elsewhere.
pub const MAX_NAME: usize = 255;

/// Whose rules a name is checked against. Match it with a `_` arm: more may be added.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Platform {
    /// Windows: the rules of the Win32 file functions and of Explorer.
    Windows,
    /// Linux, macOS and the other Unix systems: only `/` and NUL are refused in a name.
    Unix,
}

impl Platform {
    /// The platform this program was built for.
    pub const HOST: Platform = if cfg!(windows) {
        Platform::Windows
    } else {
        Platform::Unix
    };
}

/// Why a name was refused. Match it with a `_` arm: more may be added.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Refusal {
    /// The name is empty or made only of spaces (any white space).
    Empty,
    /// The name is `.` or `..`, which every system keeps for the folder itself and its parent.
    Dots,
    /// The name holds this character, which the platform does not allow: `/` everywhere, and
    /// on Windows also `<`, `>`, `:`, `"`, `\`, `|`, `?` and `*`.
    Forbidden(char),
    /// The name holds a control character: NUL everywhere, and on Windows every character
    /// below U+0020.
    Control,
    /// The name ends with a dot, which Windows drops (so the file would get another name).
    TrailingDot,
    /// The name ends with a space, which Windows drops.
    TrailingSpace,
    /// The name is one Windows keeps for a device (`CON`, `PRN`, `AUX`, `NUL`, `COM1` to
    /// `COM9`, `LPT1` to `LPT9`, `CONIN$`, `CONOUT$`), with or without an extension, in any
    /// case.
    Reserved,
    /// The name is longer than [`MAX_NAME`] UTF-16 units on Windows, or bytes elsewhere.
    TooLong,
}

impl Refusal {
    /// The reason as an English sentence an application can show under the field. An
    /// application in another language matches the refusal and words it itself.
    pub fn message(self) -> String {
        match self {
            Refusal::Empty => "Type a name.".into(),
            Refusal::Dots => "A name cannot be \".\" or \"..\".".into(),
            Refusal::Forbidden(c) => format!("A name cannot contain {c}"),
            Refusal::Control => "A name cannot contain control characters.".into(),
            Refusal::TrailingDot => "A name cannot end with a dot.".into(),
            Refusal::TrailingSpace => "A name cannot end with a space.".into(),
            Refusal::Reserved => "This name is reserved by Windows.".into(),
            Refusal::TooLong => "This name is too long.".into(),
        }
    }
}

/// Whether `name` can be the name of a file or folder on `platform`: `Ok`, or the first
/// reason it cannot, in this order: [`Empty`](Refusal::Empty), [`Dots`](Refusal::Dots), the
/// first character that is not allowed ([`Forbidden`](Refusal::Forbidden) or
/// [`Control`](Refusal::Control)), then on Windows a trailing dot or space and a reserved
/// device name, and last the length.
///
/// It checks one name, not a path: a separator is a refused character. It does not look at
/// the disk, so a name that is already taken passes; that check is the application's.
pub fn check_name(name: &str, platform: Platform) -> Result<(), Refusal> {
    if name.chars().all(char::is_whitespace) {
        return Err(Refusal::Empty);
    }
    if name == "." || name == ".." {
        return Err(Refusal::Dots);
    }
    let windows = platform == Platform::Windows;
    for c in name.chars() {
        if c == '\0' || (windows && c < ' ') {
            return Err(Refusal::Control);
        }
        if c == '/' || (windows && "<>:\"\\|?*".contains(c)) {
            return Err(Refusal::Forbidden(c));
        }
    }
    if windows {
        if name.ends_with('.') {
            return Err(Refusal::TrailingDot);
        }
        if name.ends_with(' ') {
            return Err(Refusal::TrailingSpace);
        }
        if reserved(name) {
            return Err(Refusal::Reserved);
        }
    }
    let length = if windows {
        name.encode_utf16().count()
    } else {
        name.len()
    };
    if length > MAX_NAME {
        return Err(Refusal::TooLong);
    }
    Ok(())
}

/// Whether Windows keeps `name` for a device: the text before the first dot, without the
/// spaces at its end, compared in any case. `COM` and `LPT` take the digits 1 to 9 and the
/// superscript digits ¹, ² and ³, which Windows reads as digits there.
fn reserved(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or(name).trim_end_matches(' ');
    let base = base.to_ascii_uppercase();
    if matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    let Some(digit) = base.strip_prefix("COM").or(base.strip_prefix("LPT")) else {
        return false;
    };
    let mut chars = digit.chars();
    matches!(
        (chars.next(), chars.next()),
        (Some('1'..='9' | '¹' | '²' | '³'), None)
    )
}

/// The bytes of `name` a rename field selects first: the text before the last dot, so that
/// typing replaces the name and keeps the extension. `notes.md` gives `notes`, and
/// `archive.tar.gz` gives `archive.tar`. A name with no dot, and one whose only dot is its
/// first character (`.gitignore`), give the whole name; so does the empty name, as an empty
/// range.
pub fn stem(name: &str) -> Range<usize> {
    match name.rfind('.') {
        Some(dot) if dot > 0 => 0..dot,
        _ => 0..name.len(),
    }
}

#[cfg(test)]
#[path = "name_tests.rs"]
mod tests;

//! One file into the macOS Trash, by asking the Finder through `osascript`.
//!
//! The Finder is asked, not `NSFileManager`, so that its "Put Back" works for the file. The price:
//! the system may ask once whether the application may control the Finder, and the Finder makes
//! its sound.

use std::path::Path;

/// The script that puts the file at `path` in the Trash; `None` for a path that is no text.
fn script(path: &Path) -> Option<String> {
    let text = path.to_str().filter(|t| !t.contains('\0'))?;
    let quoted = text.replace('\\', "\\\\").replace('"', "\\\"");
    Some(format!(
        "tell application \"Finder\" to delete {{ POSIX file \"{quoted}\" }}"
    ))
}

/// Puts the regular file at `path` in the Trash. It waits for the Finder.
#[cfg(target_os = "macos")]
pub(super) fn send(path: &Path) -> Result<(), String> {
    let name = path.file_name().ok_or("the file has no name")?;
    let folder = path.parent().ok_or("the file has no folder")?;
    let real = std::fs::canonicalize(folder)
        .map_err(|e| e.to_string())?
        .join(name);
    let script = script(&real).ok_or("the Finder cannot be given this file's name")?;
    let out = std::process::Command::new("osascript")
        .args(["-e", &script])
        .output()
        .map_err(|e| format!("the Finder could not be asked: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let why = String::from_utf8_lossy(&out.stderr);
        Err(format!("the Finder did not take it: {}", why.trim()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_cannot_end_the_scripts_text() {
        assert_eq!(
            script(Path::new("/a/b c.md")).as_deref(),
            Some(r#"tell application "Finder" to delete { POSIX file "/a/b c.md" }"#)
        );
        assert_eq!(
            script(Path::new(r#"/a/" & x & "\.md"#)).as_deref(),
            Some(r#"tell application "Finder" to delete { POSIX file "/a/\" & x & \"\\.md" }"#)
        );
        assert_eq!(script(Path::new("/a\0b")), None);
    }
}

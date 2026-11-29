//! The one Unix call the key's storage needs that the standard library does not make: which
//! user this process acts as, so the key's folder and file can be checked to be that user's.
//! Deliberately not here: the checks themselves, and anything about files.

/// The effective user id of this process: the one the system checks file access against.
pub(super) fn effective_user() -> u32 {
    // SAFETY: `geteuid` takes no argument, touches no memory and cannot fail.
    unsafe { libc::geteuid() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_this_process_makes_is_owned_by_its_effective_user() {
        use std::os::unix::fs::MetadataExt;
        let path = std::env::temp_dir().join(format!("mdshared-runs-euid-{}", std::process::id()));
        std::fs::write(&path, b"x").expect("a file");
        let owner = std::fs::metadata(&path).expect("there").uid();
        let _ = std::fs::remove_file(&path);
        assert_eq!(owner, effective_user());
        assert_eq!(effective_user(), effective_user());
    }
}

//! The effective user id of this process, for the Unix modules that name or check things per user
//! (`autostart`'s `launchctl` domain; `single_local`'s private folder). One call; no state.

/// The effective user id (`geteuid`), which cannot fail.
pub(crate) fn effective() -> u32 {
    // SAFETY: geteuid takes no arguments, touches no memory of ours and always succeeds.
    unsafe { libc::geteuid() }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_user_id_is_the_owner_of_a_file_this_process_makes() {
        use std::os::unix::fs::MetadataExt;
        let path = std::env::temp_dir().join(format!("mdshared-user-id-{}", std::process::id()));
        std::fs::write(&path, b"").unwrap();
        let owner = std::fs::metadata(&path).unwrap().uid();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(super::effective(), owner);
    }
}

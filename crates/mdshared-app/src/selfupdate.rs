//! Replacing the application's own files with downloaded ones.
//!
//! A new file is first written beside its target as `<name>.new` and checked there. On Windows,
//! [`swap_in`] gives the original file a second name, `<name>.old`, then replaces the installed
//! name in one operation. A running process keeps its old image and the next launch gets the new
//! one. Where that operation is unavailable, the original is renamed aside first. If a later
//! file fails to swap, the updater tries to put the earlier ones back in reverse order.
//! [`clean_up`] removes what an earlier update left behind, once the old process has gone.
//! A target may be a folder (a macOS `.app` bundle): it is staged, swapped and retired whole.

use std::io;
use std::path::{Path, PathBuf};

#[cfg(windows)]
mod windows;

pub(crate) fn with_suffix(target: &Path, suffix: &str) -> PathBuf {
    let mut name = target.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

/// Where the new copy of `target` is written and checked before it is swapped in.
pub fn staged(target: &Path) -> PathBuf {
    with_suffix(target, ".new")
}

/// Where the replaced copy of `target` waits until it can be deleted.
pub fn retired(target: &Path) -> PathBuf {
    with_suffix(target, ".old")
}

/// Removes a file or a folder with everything in it. Nothing there is no error.
pub fn remove_any(path: &Path) -> io::Result<()> {
    let result = match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => std::fs::remove_dir_all(path),
        Ok(_) => std::fs::remove_file(path),
        Err(e) => Err(e),
    };
    match result {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// Puts every target's staged file in its place.
///
/// Every staged file must exist before the first swap. If a swap fails, the function attempts
/// to restore the earlier targets and put their replacements back at the staged names.
pub fn swap_in(targets: &[PathBuf]) -> io::Result<()> {
    swap(targets, false)
}

/// The Windows updater holds its install lock and has checked that the targets and stages are
/// regular files. A retired copy of a missing target may be the only good copy left. Leave it
/// where it is even on success, and put back only files this swap actually moved aside.
#[cfg(windows)]
pub(crate) fn swap_in_preserving_backups(targets: &[PathBuf]) -> io::Result<()> {
    swap(targets, true)
}

fn swap(targets: &[PathBuf], preserve_backups: bool) -> io::Result<()> {
    for target in targets {
        if !staged(target).exists() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("{} is missing", staged(target).display()),
            ));
        }
    }
    let mut done = Vec::new();
    for target in targets {
        match swap_one(target, preserve_backups) {
            Ok(swapped) => done.push((target, swapped)),
            Err(e) => {
                for (earlier, swapped) in done.into_iter().rev() {
                    #[cfg(windows)]
                    if swapped == Swapped::Replaced {
                        // Restore the old image without leaving the installed name empty.
                        _ = windows::rollback(earlier);
                        continue;
                    }
                    // Best effort: put the new file back where it was staged, then the old one back.
                    _ = std::fs::rename(earlier, staged(earlier));
                    if swapped == Swapped::MovedAside || !preserve_backups {
                        _ = std::fs::rename(retired(earlier), earlier);
                    }
                }
                return Err(e);
            }
        }
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
enum Swapped {
    NoTarget,
    MovedAside,
    #[cfg(windows)]
    Replaced,
}

fn swap_one(target: &Path, preserve_backups: bool) -> io::Result<Swapped> {
    let stage = staged(target);
    if preserve_backups && !target.exists() {
        return std::fs::rename(stage, target).map(|()| Swapped::NoTarget);
    }
    let old = retired(target);
    // A copy retired by an earlier update: gone unless a process of that version still runs, and
    // then this update has to wait for it.
    // A bundle's retired copy is a folder; a file's is a file, and anything else in its place is
    // left alone (the swap fails and is undone).
    if target.is_dir() {
        remove_any(&old)?;
    } else {
        match std::fs::remove_file(&old) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    let had_target = target.exists();
    #[cfg(windows)]
    if had_target {
        return windows::swap(target, &stage, &old);
    }
    rename_into_place(target, &stage, &old, had_target)
}

fn rename_into_place(
    target: &Path,
    stage: &Path,
    old: &Path,
    had_target: bool,
) -> io::Result<Swapped> {
    if had_target {
        std::fs::rename(target, old)?;
    }
    if let Err(e) = std::fs::rename(stage, target) {
        if had_target {
            _ = std::fs::rename(old, target);
        }
        return Err(e);
    }
    Ok(if had_target {
        Swapped::MovedAside
    } else {
        Swapped::NoTarget
    })
}

/// Deletes the retired and staged copies of `targets`, as far as the system allows. A retired
/// file that a process still runs stays until a later call.
pub fn clean_up(targets: &[PathBuf]) {
    for target in targets {
        _ = remove_any(&retired(target));
        _ = remove_any(&staged(target));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn dir(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("mdview-selfupdate-{name}-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn read(p: &Path) -> String {
        std::fs::read_to_string(p).unwrap()
    }

    #[test]
    fn both_files_are_replaced_and_the_old_ones_kept_aside() {
        let d = dir("ok");
        let (app, engine) = (d.join("app.exe"), d.join("engine.exe"));
        std::fs::write(&app, "app 1").unwrap();
        std::fs::write(&engine, "engine 1").unwrap();
        std::fs::write(staged(&app), "app 2").unwrap();
        std::fs::write(staged(&engine), "engine 2").unwrap();
        // Left by an earlier update.
        std::fs::write(retired(&app), "app 0").unwrap();

        swap_in(&[app.clone(), engine.clone()]).unwrap();
        assert_eq!(read(&app), "app 2");
        assert_eq!(read(&engine), "engine 2");
        assert_eq!(read(&retired(&app)), "app 1");
        assert_eq!(read(&retired(&engine)), "engine 1");
        assert!(!staged(&app).exists() && !staged(&engine).exists());

        clean_up(&[app.clone(), engine.clone()]);
        assert!(!retired(&app).exists() && !retired(&engine).exists());
        assert_eq!(read(&app), "app 2");
        _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_missing_staged_file_changes_nothing() {
        let d = dir("missing");
        let (app, engine) = (d.join("app.exe"), d.join("engine.exe"));
        std::fs::write(&app, "app 1").unwrap();
        std::fs::write(&engine, "engine 1").unwrap();
        std::fs::write(staged(&app), "app 2").unwrap();

        assert!(swap_in(&[app.clone(), engine.clone()]).is_err());
        assert_eq!(read(&app), "app 1");
        assert_eq!(read(&engine), "engine 1");
        assert_eq!(read(&staged(&app)), "app 2");
        assert!(!retired(&app).exists());
        _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_folder_is_swapped_whole_and_its_old_copy_removed_later() {
        let d = dir("bundle");
        let app = d.join("mdtest.app");
        let file = |root: &Path| root.join("Contents/MacOS/mdtest");
        for (root, text) in [(app.clone(), "app 1"), (staged(&app), "app 2")] {
            std::fs::create_dir_all(file(&root).parent().unwrap()).unwrap();
            std::fs::write(file(&root), text).unwrap();
        }
        // A retired copy of an earlier update is in the way, and goes.
        std::fs::create_dir_all(retired(&app).join("Contents")).unwrap();
        swap_in(std::slice::from_ref(&app)).unwrap();
        assert_eq!(read(&file(&app)), "app 2");
        assert_eq!(read(&file(&retired(&app))), "app 1");
        assert!(!staged(&app).exists());
        clean_up(std::slice::from_ref(&app));
        assert!(!retired(&app).exists());
        assert_eq!(read(&file(&app)), "app 2");
        _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_failure_on_the_second_file_puts_the_first_back() {
        let d = dir("rollback");
        let (app, engine) = (d.join("app.exe"), d.join("engine.exe"));
        std::fs::write(&app, "app 1").unwrap();
        std::fs::write(&engine, "engine 1").unwrap();
        std::fs::write(staged(&app), "app 2").unwrap();
        std::fs::write(staged(&engine), "engine 2").unwrap();
        // A folder where the engine's retired copy would go cannot be removed as a file, so the
        // engine's swap fails after the application's has been done.
        std::fs::create_dir_all(retired(&engine).join("in-the-way")).unwrap();

        assert!(swap_in(&[app.clone(), engine.clone()]).is_err());
        assert_eq!(read(&app), "app 1");
        assert_eq!(read(&engine), "engine 1");
        assert_eq!(read(&staged(&app)), "app 2");
        assert_eq!(read(&staged(&engine)), "engine 2");
        assert!(!retired(&app).exists());
        _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(windows)]
    #[test]
    fn a_running_executable_is_replaced_in_one_step_and_keeps_its_retired_image() {
        // The test binary itself stands in for the application: copy it, run the copy, and
        // replace the copy's file while it runs.
        let d = dir("running");
        let app = d.join("app.exe");
        std::fs::copy(std::env::current_exe().unwrap(), &app).unwrap();
        // The guarded updater uses this verbatim Windows path form.
        let app = app.canonicalize().unwrap();
        std::fs::write(staged(&app), "new").unwrap();
        let mut child = std::process::Command::new(&app)
            .args([
                "--ignored",
                "--exact",
                "selfupdate::tests::holds_its_image_for_the_swap_test",
            ])
            .env("MDSHARED_SELFUPDATE_TEST_CHILD", "1")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let swapped = swap_one(&app, false);
        let new = std::fs::read_to_string(&app);
        let running = child.try_wait();
        let retired_while_running = std::fs::remove_file(retired(&app));
        drop(child.stdin.take());
        assert!(child.wait().unwrap().success());
        assert!(running.unwrap().is_none());
        assert_eq!(swapped.unwrap(), Swapped::Replaced);
        assert_eq!(new.unwrap(), "new");
        assert!(retired_while_running.is_err());
        clean_up(std::slice::from_ref(&app));
        assert!(
            !retired(&app).exists(),
            "deleted once the old process has gone"
        );
        _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "helper process for the running executable test"]
    fn holds_its_image_for_the_swap_test() {
        if std::env::var_os("MDSHARED_SELFUPDATE_TEST_CHILD").is_some() {
            io::copy(&mut io::stdin().lock(), &mut io::sink()).unwrap();
        }
    }
}

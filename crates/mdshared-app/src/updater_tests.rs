use super::*;
use crate::update::sha256_hex;
use std::cell::RefCell;

// The Linux installation's hold on its files, through the public entry points and the swap.
#[cfg(target_os = "linux")]
#[path = "updater_linux_tests.rs"]
mod linux;

// Generic swap tests use manufactured targets even on Linux. There, exercise the same
// staging and swap with a fixture verifier; the public entry points also have guard tests.
#[cfg(target_os = "linux")]
fn install(offer: &Offer, files: &Files, fetch: Fetch) -> Result<(), String> {
    install_checked(offer, files, fetch, |_| true)
}

#[cfg(target_os = "linux")]
fn clean_up(files: &Files) {
    clean_up_checked(files, |_| true);
}

#[cfg(target_os = "linux")]
fn spawn_install(
    app: App,
    offer: Offer,
    files: Files,
    fetch: FetchFn,
    post: impl Fn(Event) + Send + 'static,
) {
    spawn_install_checked(app, offer, files, fetch, post, |_| true);
}

// The historical fixture supplies a path in place of the runtime verifier. Runtime
// identity is tested separately, including rejection through the public entry points.
#[cfg(not(windows))]
fn appimage_files(value: Option<&std::ffi::OsStr>) -> Option<Files> {
    crate::appimage::path_from(value).and_then(super::appimage_files)
}

const APP: App = App {
    name: "mdtest",
    version: "0.2.0",
    manifest_url: "https://example.com/update.txt",
    manifest_env: "MDSHARED_TEST_UPDATE_MANIFEST",
    engine: Some("mdtest-engine"),
    extras: &[],
    uninstall_key: None,
};
const ALONE: App = App {
    engine: None,
    ..APP
};

/// A manifest with an entry for the platform the tests run on.
fn manifest(version: &str, app: &[u8], engine: Option<&[u8]>) -> String {
    let p = Platform::current().map_or("linux-x86_64", Platform::key_prefix);
    manifest_for(p, version, app, engine)
}

fn manifest_for(p: &str, version: &str, app: &[u8], engine: Option<&[u8]>) -> String {
    let mut m = format!(
        "manifest: 1\nversion: {version}\nnotes: Faster.\n{p}.asset: app.exe\n\
         {p}.url: https://example.com/app\n{p}.sha256: {}\n",
        sha256_hex(app)
    );
    if let Some(engine) = engine {
        m.push_str(&format!(
            "{p}.engine.url: https://example.com/engine\n{p}.engine.sha256: {}\n",
            sha256_hex(engine)
        ));
    }
    m
}

fn win_manifest(version: &str, app: &[u8], engine: Option<&[u8]>) -> String {
    manifest_for("windows-x86_64", version, app, engine)
}

/// An offer as the Windows build reads a manifest, whatever this test runs on.
fn win_offer(app: &App, manifest: &str, current: &Version) -> Result<Option<Offer>, String> {
    offer_for(app, manifest.as_bytes(), current, Platform::WindowsX64)
}

fn files(name: &str, engine: bool) -> Files {
    let dir = std::env::temp_dir().join(format!("mdshared-updater-{name}-{}", std::process::id()));
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut std::fs::DirBuilder::new(), 0o700)
        .create(&dir)
        .unwrap();
    #[cfg(not(unix))]
    std::fs::create_dir(&dir).unwrap();
    let files = Files {
        app: dir.join("app.exe"),
        engine: engine.then(|| dir.join("engine.exe")),
        extras: Vec::new(),
    };
    std::fs::write(&files.app, "app 1").unwrap();
    if let Some(engine) = &files.engine {
        std::fs::write(engine, "engine 1").unwrap();
    }
    files
}

fn read(p: &std::path::Path) -> String {
    std::fs::read_to_string(p).unwrap()
}

/// A release of `ALONE` whose executable reads "app 2", for the threads (a `FetchFn` cannot
/// capture anything).
fn release_fetch(url: &str, _: usize, _: Duration) -> Result<Vec<u8>, String> {
    if url.ends_with(".txt") {
        Ok(manifest("0.3.0", b"app 2", None).into_bytes())
    } else {
        Ok(b"app 2".to_vec())
    }
}

#[test]
fn a_missing_engine_of_this_version_is_put_in_place() {
    let files = files("restore", true);
    let engine = files.engine.clone().unwrap();
    let fetch = |url: &str, _: usize, _: Duration| -> Result<Vec<u8>, String> {
        assert!(url.ends_with("/engine"), "{url}");
        Ok(b"engine 2".to_vec())
    };
    let this = win_manifest("0.2.0", b"app 1", Some(b"engine 2"));
    let w = Platform::WindowsX64;
    // There: nothing to do, nothing fetched.
    assert_eq!(
        restore_engine(&APP, &files, this.as_bytes(), w, &fetch),
        Ok(false)
    );
    assert_eq!(read(&engine), "engine 1");
    std::fs::remove_file(&engine).unwrap();
    // A manifest of another version, or one without the engine: left to the update.
    let newer = win_manifest("0.3.0", b"app 2", Some(b"engine 2"));
    assert_eq!(
        restore_engine(&APP, &files, newer.as_bytes(), w, &fetch),
        Ok(false)
    );
    let bare = win_manifest("0.2.0", b"app 1", None);
    assert_eq!(
        restore_engine(&APP, &files, bare.as_bytes(), w, &fetch),
        Ok(false)
    );
    // A wrong hash leaves nothing behind.
    let wrong = win_manifest("0.2.0", b"app 1", Some(b"something else"));
    assert!(restore_engine(&APP, &files, wrong.as_bytes(), w, &fetch).is_err());
    assert!(!engine.exists() && !selfupdate::staged(&engine).exists());
    assert_eq!(
        restore_engine(&APP, &files, this.as_bytes(), w, &fetch),
        Ok(true)
    );
    assert_eq!(read(&engine), "engine 2");
    _ = std::fs::remove_dir_all(files.app.parent().unwrap());
}

#[test]
fn a_bundle_is_found_from_its_executable() {
    let p = |s: &str| std::path::Path::new(s).to_path_buf();
    assert_eq!(
        bundle_of(&p("/Applications/mdview.app/Contents/MacOS/mdview")),
        Some(p("/Applications/mdview.app"))
    );
    assert_eq!(bundle_of(&p("/usr/local/bin/mdview")), None);
    assert_eq!(bundle_of(&p("/x/target/release/mdview")), None);
    assert_eq!(bundle_of(&p("/x/mdview/Contents/MacOS/mdview")), None);
}

#[test]
fn the_macos_builds_read_a_manifest_of_their_own() {
    assert_eq!(
        macos_manifest("https://example.com/dl/mdview-update.txt"),
        "https://example.com/dl/mdview-update-macos.txt"
    );
    assert_eq!(
        macos_manifest("https://example.com/m"),
        "https://example.com/m-macos"
    );
}

#[test]
fn a_named_manifest_replaces_the_application_s_own_and_none_leaves_it() {
    let own = if cfg!(target_os = "macos") {
        "https://example.com/update-macos.txt"
    } else {
        "https://example.com/update.txt"
    };
    assert_eq!(chosen_manifest("https://example.com/update.txt", None), own);
    assert_eq!(
        chosen_manifest(
            "https://example.com/update.txt",
            Some("https://example.com/trial.txt".into())
        ),
        "https://example.com/trial.txt"
    );
    // With the variable unset, either way the application's own manifest is read.
    assert_eq!(APP.manifest_url(), own);
}

#[test]
fn a_release_build_honours_the_named_manifest_only_once_it_is_allowed() {
    // A debug build always honours it; a release build only after the call, which cannot be
    // taken back, so this is the only test that makes it.
    let before = MANIFEST_ENV_ALLOWED.load(std::sync::atomic::Ordering::Relaxed);
    assert_eq!(manifest_env_honoured(), cfg!(debug_assertions) || before);
    allow_manifest_env();
    assert!(manifest_env_honoured());
}

#[test]
fn the_threads_post_what_happened() {
    use std::sync::mpsc::channel;
    let wait = Duration::from_secs(20);
    let files = files("threads", false);
    let (tx, rx) = channel();
    let post = move |e: Event| _ = tx.send(e);

    // A launch with no look due only cleans up; one that is due answers as automatic.
    spawn_at_launch(ALONE, files.clone(), false, release_fetch, post.clone());
    spawn_at_launch(ALONE, files.clone(), true, release_fetch, post.clone());
    let Ok(Event::Checked {
        manual: false,
        result: Ok(Some(found)),
    }) = rx.recv_timeout(wait)
    else {
        panic!("the look at launch did not post an offer");
    };
    assert_eq!(found.version.to_string(), "0.3.0");

    spawn_check(ALONE, true, release_fetch, post.clone());
    assert!(matches!(
        rx.recv_timeout(wait),
        Ok(Event::Checked {
            manual: true,
            result: Ok(Some(_))
        })
    ));

    spawn_install(ALONE, found, files.clone(), release_fetch, post);
    assert!(matches!(
        rx.recv_timeout(wait),
        Ok(Event::Installed(Ok(())))
    ));
    assert_eq!(read(&files.app), "app 2");
    // Nothing else was posted: the launch that was not due said nothing.
    assert!(rx.try_recv().is_err());
    _ = std::fs::remove_dir_all(files.app.parent().unwrap());
}

#[test]
fn only_a_newer_version_with_every_file_is_an_offer() {
    let current = APP.current_version();
    let newer = win_manifest("0.3.0", b"a", Some(b"e"));
    let o = win_offer(&APP, &newer, &current).unwrap().unwrap();
    assert_eq!(o.version.to_string(), "0.3.0");
    assert_eq!(o.notes.as_deref(), Some("Faster."));
    assert_eq!(o.app.url, "https://example.com/app");
    assert_eq!(o.engine.unwrap().sha256, sha256_hex(b"e"));

    for not_offered in [
        win_manifest("0.2.0", b"a", Some(b"e")),
        win_manifest("0.1.9", b"a", Some(b"e")),
        win_manifest("0.3.0", b"a", None),
    ] {
        assert_eq!(win_offer(&APP, &not_offered, &current), Ok(None));
    }
    assert!(win_offer(&APP, "<html>Not Found</html>", &current).is_err());

    // An application with one executable needs no engine, and ignores one that is listed.
    for engine in [None, Some(&b"e"[..])] {
        let m = win_manifest("0.3.0", b"a", engine);
        let o = win_offer(&ALONE, &m, &current).unwrap().unwrap();
        assert_eq!(o.engine, None);
    }
}

#[test]
fn install_checks_every_hash_before_anything_is_replaced() {
    let files = files("install", true);
    let engine = files.engine.clone().unwrap();
    let m = win_manifest("9.0.0", b"app 2", Some(b"engine 2"));
    let o = win_offer(&APP, &m, &APP.current_version())
        .unwrap()
        .unwrap();

    // The engine arrives damaged: nothing changes, and no download is left behind.
    let asked = RefCell::new(Vec::new());
    let damaged = |url: &str, _: usize, _: Duration| {
        asked.borrow_mut().push(url.to_string());
        Ok(if url.ends_with("/app") {
            b"app 2".to_vec()
        } else {
            b"engine 2, damaged".to_vec()
        })
    };
    let err = install(&o, &files, &damaged).unwrap_err();
    assert!(err.contains("engine.exe"), "{err}");
    assert_eq!(asked.borrow().len(), 2);
    assert_eq!(read(&files.app), "app 1");
    assert_eq!(read(&engine), "engine 1");
    assert!(!selfupdate::staged(&files.app).exists());
    assert!(!selfupdate::staged(&engine).exists());

    // A failed download likewise.
    let offline = |_: &str, _: usize, _: Duration| Err("Timeout".to_string());
    assert_eq!(install(&o, &files, &offline), Err("Timeout".to_string()));
    assert_eq!(read(&files.app), "app 1");

    let good = |url: &str, _: usize, _: Duration| {
        Ok(if url.ends_with("/app") {
            b"app 2".to_vec()
        } else {
            b"engine 2".to_vec()
        })
    };
    install(&o, &files, &good).unwrap();
    assert_eq!(read(&files.app), "app 2");
    assert_eq!(read(&engine), "engine 2");
    assert_eq!(read(&selfupdate::retired(&files.app)), "app 1");
    clean_up(&files);
    assert!(!selfupdate::retired(&files.app).exists());
    assert!(!selfupdate::retired(&engine).exists());
    _ = std::fs::remove_dir_all(files.app.parent().unwrap());
}

const WITH_AI: App = App {
    manifest_url: "https://example.com/update-2.txt",
    extras: &["mdtest-ai"],
    ..APP
};

/// A format-2 Windows manifest: the app, the engine and, when given, the further file.
fn win_manifest_2(version: &str, ai: Option<&[u8]>) -> String {
    let mut m =
        win_manifest(version, b"app 2", Some(b"engine 2")).replace("manifest: 1", "manifest: 2");
    if let Some(ai) = ai {
        m.push_str(&format!(
            "windows-x86_64.mdtest-ai.url: https://example.com/ai\n\
             windows-x86_64.mdtest-ai.sha256: {}\n",
            sha256_hex(ai)
        ));
    }
    m
}

fn release_2(url: &str, _: usize, _: Duration) -> Result<Vec<u8>, String> {
    Ok(match url.rsplit('/').next().unwrap_or("") {
        "app" => b"app 2".to_vec(),
        "engine" => b"engine 2".to_vec(),
        "ai" => b"ai 2".to_vec(),
        _ => return Err(format!("no such file: {url}")),
    })
}

#[test]
fn further_files_are_needed_installed_and_restored() {
    let current = WITH_AI.current_version();
    // Windows: a release without the further file is not an offer; with it, it is.
    let bare = win_manifest_2("9.0.0", None);
    assert_eq!(win_offer(&WITH_AI, &bare, &current), Ok(None));
    let full = win_manifest_2("9.0.0", Some(b"ai 2"));
    let o = win_offer(&WITH_AI, &full, &current).unwrap().unwrap();
    assert_eq!(o.extras.len(), 1);
    assert_eq!(o.extras[0].url, "https://example.com/ai");
    // An application without further files ignores them.
    let o1 = win_offer(&APP, &full, &current).unwrap().unwrap();
    assert!(o1.extras.is_empty());
    // Elsewhere they are inside the AppImage or the bundle.
    let linux = full.replace("windows-x86_64", "linux-x86_64");
    let ol = offer_for(&WITH_AI, linux.as_bytes(), &current, Platform::LinuxX64)
        .unwrap()
        .unwrap();
    assert!(ol.extras.is_empty() && ol.engine.is_none());

    // Install replaces all three; a damaged further file replaces nothing.
    let mut files = files("extras", true);
    let ai = files.app.parent().unwrap().join("ai.exe");
    std::fs::write(&ai, "ai 1").unwrap();
    files.extras = vec![ai.clone()];
    let damaged = |url: &str, n: usize, t: Duration| {
        if url.ends_with("/ai") {
            Ok(b"ai 2, damaged".to_vec())
        } else {
            release_2(url, n, t)
        }
    };
    let err = install(&o, &files, &damaged).unwrap_err();
    assert!(err.contains("ai.exe"), "{err}");
    assert_eq!(read(&files.app), "app 1");
    assert_eq!(read(&ai), "ai 1");
    assert!(!selfupdate::staged(&ai).exists());
    // A copy that does not know the further file cannot take this offer.
    let mut short = files.clone();
    short.extras.clear();
    assert!(install(&o, &short, &release_2).is_err());
    assert_eq!(read(&files.app), "app 1");
    install(&o, &files, &release_2).unwrap();
    assert_eq!(read(&files.app), "app 2");
    assert_eq!(read(files.engine.as_ref().unwrap()), "engine 2");
    assert_eq!(read(&ai), "ai 2");
    clean_up(&files);

    // Restore: a copy updated by an older build has no further file; a manifest of its own
    // version puts it in place, and leaves the engine that is there alone.
    std::fs::remove_file(&ai).unwrap();
    let this = win_manifest_2("0.2.0", Some(b"ai 2"));
    let w = Platform::WindowsX64;
    let asked = RefCell::new(Vec::new());
    let fetch = |url: &str, n: usize, t: Duration| {
        asked.borrow_mut().push(url.to_string());
        release_2(url, n, t)
    };
    assert_eq!(
        restore_engine(&WITH_AI, &files, this.as_bytes(), w, &fetch),
        Ok(true)
    );
    assert_eq!(read(&ai), "ai 2");
    assert_eq!(*asked.borrow(), ["https://example.com/ai"]);
    // Nothing missing: nothing fetched.
    assert_eq!(
        restore_engine(&WITH_AI, &files, this.as_bytes(), w, &fetch),
        Ok(false)
    );
    assert_eq!(asked.borrow().len(), 1);
    _ = std::fs::remove_dir_all(files.app.parent().unwrap());
}

#[test]
fn an_application_with_one_executable_installs_one_file() {
    let files = files("alone", false);
    let m = manifest("9.0.0", b"app 2", None);
    let o = offer(&ALONE, m.as_bytes(), &ALONE.current_version())
        .unwrap()
        .unwrap();
    let asked = RefCell::new(0);
    let good = |_: &str, _: usize, _: Duration| {
        *asked.borrow_mut() += 1;
        Ok(b"app 2".to_vec())
    };
    install(&o, &files, &good).unwrap();
    assert_eq!(*asked.borrow(), 1);
    assert_eq!(read(&files.app), "app 2");
    _ = std::fs::remove_dir_all(files.app.parent().unwrap());
}

/// A manifest listing both platforms: the Windows one with its engine, the Linux one without.
fn both_platforms(version: &str) -> String {
    format!(
        "{}{}",
        win_manifest(version, b"win app", Some(b"win engine")),
        manifest_for("linux-x86_64", version, b"linux app", None)
            .lines()
            .skip(3)
            .map(|l| format!("{l}\n"))
            .collect::<String>()
    )
}

#[test]
fn each_platform_picks_its_own_entry_of_a_shared_manifest() {
    let m = both_platforms("0.3.0");
    let current = APP.current_version();
    let win = offer_for(&APP, m.as_bytes(), &current, Platform::WindowsX64);
    let win = win.unwrap().unwrap();
    assert_eq!(win.app.sha256, sha256_hex(b"win app"));
    assert_eq!(win.engine.unwrap().sha256, sha256_hex(b"win engine"));
    let linux = offer_for(&APP, m.as_bytes(), &current, Platform::LinuxX64);
    let linux = linux.unwrap().unwrap();
    assert_eq!(linux.app.sha256, sha256_hex(b"linux app"));
    assert_eq!(linux.engine, None);
    // The application with one executable reads the same manifest the same way.
    let alone = offer_for(&ALONE, m.as_bytes(), &current, Platform::LinuxX64);
    assert_eq!(alone.unwrap().unwrap().app.sha256, sha256_hex(b"linux app"));
}

#[test]
fn a_linux_release_needs_no_engine_key_even_for_an_application_with_an_engine() {
    let m = manifest_for("linux-x86_64", "0.3.0", b"a", None);
    let o = offer_for(
        &APP,
        m.as_bytes(),
        &APP.current_version(),
        Platform::LinuxX64,
    );
    let o = o.unwrap().unwrap();
    assert_eq!(o.engine, None);
    // Windows still demands it.
    let w = manifest_for("windows-x86_64", "0.3.0", b"a", None);
    let w = offer_for(
        &APP,
        w.as_bytes(),
        &APP.current_version(),
        Platform::WindowsX64,
    );
    assert_eq!(w, Ok(None));
}

#[test]
fn a_verified_image_needs_a_writable_folder_to_become_an_update_target() {
    use std::ffi::OsStr;
    let files = files("verified-appimage", false);
    let dir = files.app.parent().unwrap().to_path_buf();
    let image = dir.join("mdtest.AppImage");
    std::fs::rename(&files.app, &image).unwrap();
    let appimage_files = |value| crate::appimage::path_from(value).and_then(super::appimage_files);
    let canonical = std::fs::canonicalize(&image).unwrap();
    assert_eq!(
        appimage_files(Some(image.as_os_str())),
        Some(Files {
            app: canonical,
            engine: None,
            extras: Vec::new(),
        })
    );
    assert_eq!(appimage_files(None), None);
    assert_eq!(appimage_files(Some(OsStr::new(""))), None);
    assert_eq!(appimage_files(Some(dir.as_os_str())), None, "a folder");
    let gone = dir.join("gone");
    assert_eq!(appimage_files(Some(gone.as_os_str())), None);
    // A read-only folder: skipped when the tests run as root, which ignores the mode.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        if !crate::appimage::folder_is_writable(&dir) {
            assert_eq!(appimage_files(Some(image.as_os_str())), None);
        }
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    _ = std::fs::remove_dir_all(dir);
}

#[cfg(not(windows))]
#[test]
fn only_an_appimage_in_a_writable_folder_updates_itself() {
    use std::ffi::OsStr;
    let files = files("appimage", false);
    let dir = files.app.parent().unwrap().to_path_buf();
    let canonical = std::fs::canonicalize(&files.app).unwrap();
    assert_eq!(
        appimage_files(Some(files.app.as_os_str())),
        Some(Files {
            app: canonical,
            engine: None,
            extras: Vec::new(),
        })
    );
    assert_eq!(appimage_files(None), None);
    assert_eq!(appimage_files(Some(OsStr::new(""))), None);
    assert_eq!(appimage_files(Some(dir.as_os_str())), None, "a folder");
    assert_eq!(appimage_files(Some(dir.join("gone").as_os_str())), None);
    // A read-only folder: skipped when the tests run as root, which ignores the mode.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        if !crate::appimage::folder_is_writable(&dir) {
            assert_eq!(appimage_files(Some(files.app.as_os_str())), None);
        }
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_installation_is_checked_after_fetch_before_swap_and_before_cleanup() {
    use std::cell::Cell;
    use std::fs;
    let files = files("recheck", false);
    let manifest = manifest_for("linux-x86_64", "9.0.0", b"app 2", None);
    let offer = offer_for(
        &APP,
        manifest.as_bytes(),
        &APP.current_version(),
        Platform::LinuxX64,
    )
    .unwrap()
    .unwrap();
    let old = selfupdate::retired(&files.app);
    let staged = selfupdate::staged(&files.app);
    let saved = files.app.with_extension("moved");
    fs::write(&old, b"keep old").unwrap();
    let lost = Cell::new(false);
    let verify = |_: &Files| !lost.get();
    let fetch = |_: &str, _: usize, _: Duration| {
        fs::rename(&files.app, &saved).unwrap();
        fs::write(&files.app, b"replacement").unwrap();
        lost.set(true);
        Ok(b"app 2".to_vec())
    };
    assert!(install_checked(&offer, &files, &fetch, verify).is_err());
    assert!(!staged.exists(), "do not stage beside an unverified image");
    assert_eq!(read(&old), "keep old");
    assert_eq!(read(&files.app), "replacement");
    fs::remove_file(&files.app).unwrap();
    fs::rename(&saved, &files.app).unwrap();

    let verify_after_staging = |_: &Files| {
        if staged.exists() && !lost.get() {
            fs::rename(&files.app, &saved).unwrap();
            fs::write(&files.app, b"replacement").unwrap();
            lost.set(true);
        }
        !lost.get()
    };
    lost.set(false);
    let fetch = |_: &str, _: usize, _: Duration| Ok(b"app 2".to_vec());
    assert!(install_checked(&offer, &files, &fetch, verify_after_staging).is_err());
    assert_eq!(read(&saved), "app 1");
    assert_eq!(read(&files.app), "replacement");
    assert_eq!(read(&old), "keep old");
    #[cfg(target_os = "linux")]
    assert_eq!(
        read(&staged),
        "app 2",
        "no failure cleanup after identity was lost"
    );

    fs::write(&staged, b"keep staged").unwrap();
    clean_up_checked(&files, verify);
    assert_eq!(read(&staged), "keep staged");
    assert_eq!(read(&old), "keep old");
    fs::remove_dir_all(files.app.parent().unwrap()).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn an_interrupted_appimage_install_can_retry_without_touching_other_entries() {
    use std::fs;
    use std::os::unix::fs::symlink;

    let files = files("stale-stage-retry", false);
    let manifest = manifest_for("linux-x86_64", "9.0.0", b"app 2", None);
    let offer = offer_for(
        &APP,
        manifest.as_bytes(),
        &APP.current_version(),
        Platform::LinuxX64,
    )
    .unwrap()
    .unwrap();
    let fetch = |_: &str, _: usize, _: Duration| Ok(b"app 2".to_vec());
    let staged = selfupdate::staged(&files.app);
    let unrelated = staged.with_extension("unrelated");
    fs::write(&unrelated, b"leave me alone").unwrap();
    symlink(&unrelated, &staged).unwrap();
    assert!(install(&offer, &files, &fetch).is_err());
    assert_eq!(fs::read_link(&staged).unwrap(), unrelated);
    fs::remove_file(&staged).unwrap();
    fs::hard_link(&unrelated, &staged).unwrap();
    assert!(install(&offer, &files, &fetch).is_err());
    assert_eq!(read(&staged), "leave me alone");
    fs::remove_file(&staged).unwrap();
    assert_eq!(read(&unrelated), "leave me alone");
    fs::create_dir(&staged).unwrap();
    assert!(install(&offer, &files, &fetch).is_err());
    assert!(staged.is_dir());
    fs::remove_dir(&staged).unwrap();

    let active = crate::appimage::lock_update(&files.app).unwrap();
    fs::write(&staged, b"partial download").unwrap();
    assert!(install(&offer, &files, &fetch).is_err());
    assert_eq!(read(&staged), "partial download");
    drop(active);

    assert_eq!(read(&files.app), "app 1");
    install(&offer, &files, &fetch).unwrap();
    assert!(!staged.exists());
    assert_eq!(read(&files.app), "app 2");
    assert_eq!(read(&selfupdate::retired(&files.app)), "app 1");
    fs::remove_dir_all(files.app.parent().unwrap()).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn an_appimage_install_locks_a_private_writable_sibling_not_the_image() {
    use std::fs;
    use std::io::Write;
    use std::os::unix::fs::{PermissionsExt, symlink};

    let files = files("writable-update-lock", false);
    let manifest = manifest_for("linux-x86_64", "9.0.0", b"app 2", None);
    let offer = offer_for(
        &APP,
        manifest.as_bytes(),
        &APP.current_version(),
        Platform::LinuxX64,
    )
    .unwrap()
    .unwrap();
    let fetch = |_: &str, _: usize, _: Duration| Ok(b"app 2".to_vec());
    let lock_path = files.app.with_file_name(format!(
        "{}.lck",
        files.app.file_name().unwrap().to_str().unwrap()
    ));
    symlink(&files.app, &lock_path).unwrap();
    assert!(install(&offer, &files, &fetch).is_err());
    assert_eq!(fs::read_link(&lock_path).unwrap(), files.app);
    fs::remove_file(&lock_path).unwrap();
    fs::hard_link(&files.app, &lock_path).unwrap();
    assert!(install(&offer, &files, &fetch).is_err());
    fs::remove_file(&lock_path).unwrap();
    fs::write(&lock_path, b"leave me alone").unwrap();
    fs::set_permissions(&lock_path, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(install(&offer, &files, &fetch).is_err());
    assert_eq!(read(&lock_path), "leave me alone");
    fs::remove_file(&lock_path).unwrap();

    fs::set_permissions(&files.app, fs::Permissions::from_mode(0o500)).unwrap();
    let image = fs::File::open(&files.app).unwrap();
    image.try_lock_shared().unwrap();
    // Another read-only opener must be able to take a shared lock at the same time.
    fs::File::open(&files.app)
        .unwrap()
        .try_lock_shared()
        .unwrap();
    let mut guard = crate::appimage::lock_update(&files.app).unwrap();
    let descriptor = guard.file_mut();
    assert_eq!(
        descriptor.metadata().unwrap().permissions().mode() & 0o777,
        0o600
    );
    descriptor.write_all(b"writable descriptor").unwrap();
    assert!(install(&offer, &files, &fetch).is_err());
    drop(guard);
    install(&offer, &files, &fetch).unwrap();
    assert_eq!(read(&files.app), "app 2");
    assert_eq!(read(&lock_path), "writable descriptor");
    fs::remove_dir_all(files.app.parent().unwrap()).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn the_staged_appimage_is_private_and_exclusive_before_the_first_write() {
    let files = files("private-stage-open", false);
    // A child owns its umask; setting it here would also affect unrelated parallel tests.
    let output = std::process::Command::new("/bin/sh")
        .args(["-c", "umask 000; exec \"$@\"", "sh"])
        .arg(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "updater::tests::probe_the_staged_appimage_open",
        ])
        .env("MDSHARED_TEST_STAGE_CHILD", selfupdate::staged(&files.app))
        .output()
        .unwrap();
    std::fs::remove_dir_all(files.app.parent().unwrap()).unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "{stdout}"
    );
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "helper run under a permissive umask by the staged AppImage open test"]
fn probe_the_staged_appimage_open() {
    use std::os::unix::fs::PermissionsExt;
    let Some(staged) = std::env::var_os("MDSHARED_TEST_STAGE_CHILD").map(PathBuf::from) else {
        return;
    };
    let mode = std::fs::metadata(staged.parent().unwrap())
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o700);
    let f = create_staged_appimage(&staged).unwrap();
    assert_eq!(f.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(f.metadata().unwrap().len(), 0);
    assert_eq!(
        create_staged_appimage(&staged).unwrap_err().kind(),
        std::io::ErrorKind::AlreadyExists
    );
}

#[cfg(unix)]
#[test]
fn an_updated_appimage_is_executable_and_the_leftovers_go() {
    use std::os::unix::fs::PermissionsExt;
    let files = files("exec", false);
    // The old file is not executable here, so the bit must come from the update.
    std::fs::set_permissions(&files.app, std::fs::Permissions::from_mode(0o644)).unwrap();
    let m = manifest_for("linux-x86_64", "9.0.0", b"app 2", None);
    let o = offer_for(
        &APP,
        m.as_bytes(),
        &APP.current_version(),
        Platform::LinuxX64,
    );
    let o = o.unwrap().unwrap();
    let good = |_: &str, _: usize, _: Duration| Ok(b"app 2".to_vec());
    install(&o, &files, &good).unwrap();
    assert_eq!(read(&files.app), "app 2");
    let mode = std::fs::metadata(&files.app).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o755);
    // The old copy waits beside it as `.old`; clean_up removes it.
    let old = selfupdate::retired(&files.app);
    assert_eq!(read(&old), "app 1");
    clean_up(&files);
    assert!(!old.exists() && !selfupdate::staged(&files.app).exists());
    _ = std::fs::remove_dir_all(files.app.parent().unwrap());
}

#[test]
fn a_cargo_build_does_not_update_itself() {
    // The test binary runs from cargo's output: `target/release/deps`, or under the build folder.
    assert_eq!(installed_files(&APP), None);
    assert_eq!(installed_files(&ALONE), None);
}

#[test]
fn a_look_is_due_at_every_launch_when_it_can_be_remembered() {
    assert!(check_due(true, true, 0, 1000), "never looked before");
    assert!(check_due(true, true, 999, 1000), "looked a second ago");
    assert!(!check_due(false, true, 0, 1000), "turned off");
    assert!(!check_due(true, false, 0, 1000), "nowhere to remember");
}

#[test]
fn a_restart_is_offered_only_once_installed_and_only_with_a_file_to_start() {
    let target = std::path::PathBuf::from("/apps/mdtest.AppImage");
    let mut u = Updates::default();
    u.preview("available");
    u.set_relaunch(Some(target.clone()));
    assert_eq!(u.relaunch_target(), None, "not before the install");
    assert!(u.begin().is_some());
    assert_eq!(u.relaunch_target(), None, "not while it downloads");
    assert!(u.finished(&APP, Err("no".into())).is_some());
    assert_eq!(u.relaunch_target(), None, "a failure keeps nothing");
    u.set_relaunch(Some(target.clone()));
    assert!(u.begin().is_some());
    assert_eq!(u.finished(&APP, Ok(())), None);
    assert_eq!(u.relaunch_target(), Some(target.as_path()));
    assert_eq!(u.about_label(), "Restart");
    // Beside the button the bar does not say that the version starts at the next opening.
    let stage = u.bar().unwrap();
    let said = Updates::bar_label_with(&APP, stage, true);
    assert!(said.ends_with("is installed. Restart to use it."), "{said}");
    assert_eq!(
        Updates::bar_label_with(&APP, stage, false),
        Updates::bar_label(&APP, stage)
    );
    assert!(Updates::bar_label(&APP, stage).contains("the next time you open"));
    // A copy with no file to start gets the plain bar and the old About button.
    let mut plain = Updates::default();
    plain.preview("installed-plain");
    assert_eq!(plain.relaunch_target(), None);
    assert_eq!(plain.about_label(), CHECK);
    plain.preview("installed");
    assert!(plain.relaunch_target().is_some());
}

#[test]
fn the_stages_follow_the_reader() {
    let mut u = Updates::default();
    assert_eq!(u.bar(), None);
    // Nothing new, and a failed look: an automatic look says nothing either way.
    assert_eq!(u.checked(&APP, false, Ok(None)), None);
    assert_eq!(u.checked(&APP, false, Err("Timeout".into())), None);
    assert_eq!(u.bar(), None);
    // One the reader asked for answers.
    let said = u.checked(&APP, true, Ok(None)).unwrap();
    assert_eq!(said, "mdtest 0.2.0 is the newest version.");
    assert!(u.checked(&APP, true, Err("Timeout".into())).is_some());
    assert_eq!(u.about_label(), CHECK);

    u.preview("available");
    let Stage::Available(offer) = u.stage().clone() else {
        panic!("an offer");
    };
    assert_eq!(u.checked(&APP, false, Ok(Some(offer.clone()))), None);
    assert_eq!(
        Updates::bar_label(&APP, u.bar().unwrap()),
        "mdtest 0.2.0 is available. Faster scrolling in long documents."
    );
    // Closing the bar hides it; the offer stays for the About dialog.
    u.dismiss();
    assert_eq!(u.bar(), None);
    assert_eq!(u.about_label(), "Update to 0.2.0");

    // A failed installation puts the offer back and says so.
    assert_eq!(u.begin(), Some(offer.clone()));
    assert_eq!(u.begin(), None, "one installation at a time");
    u.dismiss();
    assert!(matches!(u.bar(), Some(Stage::Installing(_))));
    let said = u.finished(&APP, Err("no match".into())).unwrap();
    assert!(said.contains("Nothing was changed"));
    assert!(matches!(u.bar(), Some(Stage::Available(_))));

    assert!(u.begin().is_some());
    assert_eq!(u.finished(&APP, Ok(())), None);
    assert_eq!(u.bar(), Some(&Stage::Installed(offer.version.clone())));
    // A later look does not step back from an installed update.
    u.checked(&APP, false, Ok(Some(offer)));
    assert!(matches!(u.stage(), Stage::Installed(_)));
}

const CLOSED_STDERR_CHILD: &str = "MDSHARED_TEST_CLOSED_STDERR_CHILD";

/// A failed look and a failed installation print a line, and `std`'s `eprintln!` panics when
/// stderr is a closed pipe; an application's release build aborts on that panic (found on
/// 2026-11-22, 0xC0000409 in mdedit). This test runs [`closed_stderr_child`] in a copy of the
/// test binary whose stderr is a pipe with no reader, and fails if the copy panics.
#[test]
fn a_closed_stderr_is_not_a_panic() {
    let (reader, writer) = std::io::pipe().expect("a pipe");
    drop(reader);
    let status = std::process::Command::new(std::env::current_exe().expect("the test binary"))
        .args([
            "--exact",
            "updater::tests::closed_stderr_child",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CLOSED_STDERR_CHILD, "1")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(writer)
        .status()
        .expect("the copy runs");
    assert!(
        status.success(),
        "the updater's prints ended a run whose stderr was closed: {status}"
    );
}

/// Prints each of the window's failure lines; it does something only when
/// [`a_closed_stderr_is_not_a_panic`] starts it.
#[test]
fn closed_stderr_child() {
    if std::env::var_os(CLOSED_STDERR_CHILD).is_none() {
        return;
    }
    let mut u = Updates::default();
    assert!(u.checked(&APP, true, Err("Timeout".into())).is_some());
    u.preview("available");
    assert!(u.begin().is_some());
    assert!(u.finished(&APP, Err("no match".into())).is_some());
}

#[test]
fn a_stated_size_is_checked_before_the_hash_and_nothing_is_replaced_when_it_differs() {
    let files = files("size", false);
    let offer = |size: Option<u64>, body: &[u8]| Offer {
        version: Version::parse("9.0.0").unwrap(),
        notes: None,
        app: Download::new("https://example.com/app", sha256_hex(body)).with_size(size),
        engine: None,
        extras: Vec::new(),
    };
    let fetch = |_: &str, _: usize, _: Duration| Ok(b"app 2".to_vec());
    for wrong in [4, 6] {
        // The hash is wrong too, and the size is what is reported.
        let e = install(&offer(Some(wrong), b"other"), &files, &fetch).unwrap_err();
        assert!(
            e.contains("5 bytes") && e.contains(&wrong.to_string()),
            "{e}"
        );
    }
    let e = install(&offer(Some(5), b"other"), &files, &fetch).unwrap_err();
    assert!(e.contains("SHA-256"), "{e}");
    assert_eq!(read(&files.app), "app 1");
    assert!(!selfupdate::staged(&files.app).exists() && !selfupdate::retired(&files.app).exists());
    install(&offer(Some(5), b"app 2"), &files, &fetch).unwrap();
    assert_eq!(read(&files.app), "app 2");
    _ = std::fs::remove_dir_all(files.app.parent().unwrap());
}

#[test]
fn an_offer_carries_the_size_the_manifest_states() {
    let current = ALONE.current_version();
    let m = win_manifest("0.3.0", b"app 2", None);
    let o = win_offer(&ALONE, &m, &current).unwrap().unwrap();
    assert_eq!(o.app.size(), None);
    let sized = format!("{m}windows-x86_64.size: 5\n");
    let o = win_offer(&ALONE, &sized, &current).unwrap().unwrap();
    assert_eq!(o.app.size(), Some(5));
}

// Cargo's detection, on folders built by hand.
const CARGO_TAG: &str = "Signature: 8a477f597d28d172789f06886806bc55\n# This file is a cache directory tag created by cargo.\n# For information about cache directory tags see https://bford.info/cachedir/\n";

fn cargo_scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("mdshared-cargo-{name}-{}", std::process::id()));
    _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn cargo_tagged(root: &std::path::Path, tag: &str) {
    std::fs::write(root.join("CACHEDIR.TAG"), tag).unwrap();
}

#[test]
fn a_genuine_cargo_layout_with_cargos_tag_counts_as_built() {
    let root = cargo_scratch("genuine");
    cargo_tagged(&root, CARGO_TAG);
    for sub in [
        "release",
        "debug",
        "release/deps",
        "debug/examples",
        "x86_64-pc-windows-msvc/release",
        "x86_64-pc-windows-msvc/debug/deps",
        "debug/build/pkg/0123abcd/out",
    ] {
        let dir = root.join(sub);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(cargo_built(&dir), "{sub}");
    }
    // A custom profile counts when it holds cargo's `.fingerprint`, and not otherwise.
    let dist = root.join("dist");
    std::fs::create_dir_all(&dist).unwrap();
    assert!(!cargo_built(&dist));
    std::fs::create_dir_all(dist.join(".fingerprint")).unwrap();
    assert!(cargo_built(&dist));
    _ = std::fs::remove_dir_all(&root);
}

fn cargo_locked(profile: &std::path::Path) {
    cargo_locked_as(profile, ".cargo-lock");
}

fn cargo_locked_as(profile: &std::path::Path, lock: &str) {
    std::fs::create_dir_all(profile).unwrap();
    std::fs::write(profile.join(lock), "").unwrap();
}

/// With `build.build-dir` set, or a `target` that existed before cargo's first build, the target
/// directory has no `CACHEDIR.TAG`; the profile folder cargo uplifts the binaries to still has
/// cargo's `.cargo-lock`, and the build directory's has `.cargo-build-lock`.
#[test]
fn an_artifact_folder_with_cargos_lock_counts_as_built_without_a_tag() {
    let root = cargo_scratch("uplifted");
    std::fs::create_dir_all(root.join("dist").join(".fingerprint")).unwrap();
    for (profile, lock, sub) in [
        ("release", ".cargo-lock", ""),
        ("debug", ".cargo-lock", "examples"),
        ("release", ".cargo-lock", "deps"),
        ("x86_64-pc-windows-msvc/release", ".cargo-lock", ""),
        // Through the `out` branch: cargo 1.100's test binaries in the build directory.
        ("debug", ".cargo-lock", "build/pkg/0123abcd/out"),
        (
            "build-dir/release",
            ".cargo-build-lock",
            "build/pkg/0123abcd/out",
        ),
        ("build-dir/release", ".cargo-build-lock", "deps"),
        // A custom profile that holds cargo's `.fingerprint` (no separate build directory).
        ("dist", ".cargo-lock", ""),
    ] {
        let profile = root.join(profile);
        cargo_locked_as(&profile, lock);
        let dir = profile.join(sub);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(cargo_built(&dir), "{}", dir.display());
    }
    assert!(!root.join("CACHEDIR.TAG").exists());
    assert!(!root.join("build-dir").join("CACHEDIR.TAG").exists());
    _ = std::fs::remove_dir_all(&root);
}

/// The lock travels with a copy of the folder: only a folder that still looks like cargo's
/// profile folder counts.
#[test]
fn a_copied_artifact_folder_under_another_name_is_an_install() {
    let root = cargo_scratch("copied");
    // `target/release` copied to `C:/Tools/mdview`, its lock and all.
    let copy = root.join("Tools").join("mdview");
    cargo_locked(&copy);
    cargo_locked_as(&copy, ".cargo-build-lock");
    std::fs::write(copy.join("mdview.exe"), "").unwrap();
    assert!(!cargo_built(&copy));
    // A custom profile's artifact folder with only the lock (its `.fingerprint` is in a separate
    // build directory) counts as installed too: the price of the rule above.
    let dist = root.join("target").join("dist");
    cargo_locked(&dist);
    assert!(!cargo_built(&dist));
    _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_release_folder_without_cargos_lock_or_tag_is_an_install() {
    let root = cargo_scratch("bare");
    let release = root.join("release");
    std::fs::create_dir_all(&release).unwrap();
    assert!(!cargo_built(&release));
    // Cargo's other files beside a binary are not its lock.
    std::fs::write(release.join(".cargo-artifact-lock"), "").unwrap();
    std::fs::write(release.join("app.d"), "").unwrap();
    assert!(!cargo_built(&release));
    // Nor is a folder of either lock's name.
    std::fs::create_dir_all(release.join(".cargo-lock")).unwrap();
    std::fs::create_dir_all(release.join(".cargo-build-lock")).unwrap();
    assert!(!cargo_built(&release));
    _ = std::fs::remove_dir_all(&root);
}

/// A link named like the lock is not cargo's lock, even when it points at a real file.
#[test]
fn a_linked_lock_does_not_count() {
    let root = cargo_scratch("linked-lock");
    let release = root.join("release");
    std::fs::create_dir_all(&release).unwrap();
    let real = root.join("real-lock");
    std::fs::write(&real, "").unwrap();
    #[cfg(windows)]
    if std::os::windows::fs::symlink_file(&real, release.join(".cargo-lock")).is_err() {
        eprintln!("skipped: this machine does not let a test make a symbolic link");
        _ = std::fs::remove_dir_all(&root);
        return;
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(&real, release.join(".cargo-lock")).unwrap();
    assert!(release.join(".cargo-lock").is_file(), "the link resolves");
    assert!(!cargo_built(&release));
    _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_lock_planted_above_an_install_does_not_disable_updates() {
    let root = cargo_scratch("planted-lock");
    std::fs::write(root.join(".cargo-lock"), "").unwrap();
    let apps = root.join("Apps");
    cargo_locked(&apps);
    let install = apps.join("Tool");
    let release = root.join("Programs").join("release");
    std::fs::create_dir_all(&install).unwrap();
    std::fs::create_dir_all(&release).unwrap();
    std::fs::write(root.join("Programs").join(".cargo-lock"), "").unwrap();
    // Not in the profile folder: a lock one, two or three levels up does not count.
    assert!(!cargo_built(&install));
    assert!(!cargo_built(&release));
    assert!(!cargo_built(&apps.join("Tool").join("release")));
    // `C:/Tools/examples/app.exe` beside `C:/Tools/.cargo-lock`: `Tools` takes the profile's
    // place in the layout, but it is not a profile folder.
    let tools = root.join("Tools");
    cargo_locked(&tools);
    let examples = tools.join("examples");
    std::fs::create_dir_all(&examples).unwrap();
    assert!(!cargo_built(&examples));
    _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_custom_profile_with_a_build_folder_needs_a_cargo_tag() {
    let root = cargo_scratch("custom-build");
    let profile = root.join("custom");
    let out = profile.join("build/pkg/0123/out");
    std::fs::create_dir_all(&out).unwrap();
    assert!(!cargo_built(&profile));
    cargo_tagged(&root, CARGO_TAG);
    assert!(cargo_built(&profile));
    assert!(cargo_built(&out));
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_tag_planted_two_levels_above_an_install_does_not_disable_updates() {
    let root = cargo_scratch("planted");
    cargo_tagged(&root, CARGO_TAG);
    let install = root.join("Apps").join("Tool");
    std::fs::create_dir_all(&install).unwrap();
    assert!(!cargo_built(&install));
    assert!(!cargo_built(&root.join("Apps")));
    // Even right above it, a folder not in cargo's layout is an install.
    cargo_tagged(&root.join("Apps"), CARGO_TAG);
    assert!(!cargo_built(&install));
    // And a folder only named like cargo's, with no tag above it, is an install too.
    let lone = cargo_scratch("lone").join("release");
    std::fs::create_dir_all(&lone).unwrap();
    assert!(!cargo_built(&lone));
    _ = std::fs::remove_dir_all(&root);
    _ = std::fs::remove_dir_all(lone.parent().unwrap());
}

#[test]
fn a_tag_without_cargos_exact_signature_does_not_count() {
    let root = cargo_scratch("signature");
    let dir = root.join("release");
    std::fs::create_dir_all(&dir).unwrap();
    for tag in [
        "created by cargo",
        "Signature: 00000000000000000000000000000000\n# This file is a cache directory tag created by cargo.\n",
        "Signature: 8a477f597d28d172789f06886806bc55\n# written by someone else\n",
        "# This file is a cache directory tag created by cargo.\nSignature: 8a477f597d28d172789f06886806bc55\n",
        "",
    ] {
        cargo_tagged(&root, tag);
        assert!(!cargo_built(&dir), "{tag:?}");
    }
    cargo_tagged(&root, &CARGO_TAG.replace('\n', "\r\n"));
    assert!(cargo_built(&dir), "CRLF line ends");
    _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_folder_named_like_the_tag_is_not_read() {
    let root = cargo_scratch("folder");
    let dir = root.join("release");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::create_dir_all(root.join("CACHEDIR.TAG")).unwrap();
    assert!(!cargo_built(&dir));
    assert_eq!(read_tag_header(&root.join("CACHEDIR.TAG"), 256), None);
    _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_large_tag_file_is_read_only_up_to_the_bound() {
    let root = cargo_scratch("large");
    let dir = root.join("release");
    std::fs::create_dir_all(&dir).unwrap();
    // Cargo's text sits after more than the bound of padding: not detected, and not read in full.
    let big = format!("{}\n{CARGO_TAG}", "x".repeat(10_000));
    cargo_tagged(&root, &big);
    let (head, n) = read_tag_header(&root.join("CACHEDIR.TAG"), CARGO_TAG_READ_LIMIT).unwrap();
    assert_eq!(
        (head.len(), n),
        (CARGO_TAG_READ_LIMIT as usize, CARGO_TAG_READ_LIMIT as usize)
    );
    assert!(!cargo_built(&dir));
    // Cargo's text first and a large file after it: the header is enough.
    cargo_tagged(&root, &format!("{CARGO_TAG}{}", "x".repeat(10_000)));
    let (_, n) = read_tag_header(&root.join("CACHEDIR.TAG"), CARGO_TAG_READ_LIMIT).unwrap();
    assert_eq!(n, CARGO_TAG_READ_LIMIT as usize);
    assert!(cargo_built(&dir));
    _ = std::fs::remove_dir_all(&root);
}

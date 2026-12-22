//! The installation end to end on macOS: small real bundles (a compiled program, signed ad hoc
//! with `codesign`, zipped with `ditto`) installed through [`crate::updater::install`]. The
//! installed program is run after each case, so "as it was" means it still starts.

use super::*;
use crate::bundle::{Blocker, blocker};
use crate::update::{Download, Version, sha256_hex};
use crate::updater::{self, Files, Offer};
use std::time::Duration;

/// "Sözlük.app" with composed and with decomposed accents.
const NFC: &str = "S\u{f6}zl\u{fc}k.app";
const NFD: &str = "So\u{308}zlu\u{308}k.app";
const ID: &str = "com.kaan88.sozluk";

fn run(program: &str, args: &[&OsStr]) -> std::process::Output {
    let out = Command::new(program).args(args).output().unwrap();
    assert!(
        out.status.success(),
        "{program} {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

/// [`run`] for `hdiutil`, tried again for up to ten seconds while it answers "Resource busy": the
/// system's disk image service does so now and then on a loaded machine, whatever it is asked.
/// Any other failure fails the test at once.
fn hdiutil(args: &[&OsStr]) {
    const PROGRAM: &str = "/usr/bin/hdiutil";
    for _ in 0..10 {
        let out = Command::new(PROGRAM).args(args).output().unwrap();
        if out.status.success() {
            return;
        }
        let why = String::from_utf8_lossy(&out.stderr);
        assert!(why.contains("Resource busy"), "{PROGRAM} {args:?}: {why}");
        std::thread::sleep(Duration::from_secs(1));
    }
    run(PROGRAM, args);
}

/// A folder of the test's own, removed (made writable first) when dropped.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let d =
            std::env::temp_dir().join(format!("mdshared-macbundle-{name}-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }

    fn join(&self, p: &str) -> PathBuf {
        self.0.join(p)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The installation takes only a bundle with an executable of the running one's name.
fn exe_name() -> std::ffi::OsString {
    std::env::current_exe()
        .unwrap()
        .file_name()
        .unwrap()
        .to_os_string()
}

fn executable(bundle: &Path) -> PathBuf {
    bundle.join("Contents/MacOS").join(exe_name())
}

/// An unsigned bundle whose program exits with `version`.
fn unsigned_bundle(bundle: &Path, id: &str, version: i32) {
    std::fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
    std::fs::create_dir_all(bundle.join("Contents/Resources")).unwrap();
    let source = bundle.with_extension("c");
    std::fs::write(&source, format!("int main(void) {{ return {version}; }}\n")).unwrap();
    run(
        "/usr/bin/cc",
        &[
            "-o".as_ref(),
            executable(bundle).as_os_str(),
            source.as_os_str(),
        ],
    );
    std::fs::remove_file(source).unwrap();
    let name = exe_name().into_string().unwrap();
    std::fs::write(
        bundle.join("Contents/Info.plist"),
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\n\
             <key>CFBundleIdentifier</key><string>{id}</string>\n\
             <key>CFBundleExecutable</key><string>{name}</string>\n\
             <key>CFBundlePackageType</key><string>APPL</string>\n\
             </dict></plist>\n"
        ),
    )
    .unwrap();
    std::fs::write(
        bundle.join("Contents/Resources/s\u{f6}zl\u{fc}k.txt"),
        format!("version {version}"),
    )
    .unwrap();
}

fn sign(bundle: &Path) {
    run(
        "/usr/bin/codesign",
        &[
            "--force".as_ref(),
            "--sign".as_ref(),
            "-".as_ref(),
            bundle.as_os_str(),
        ],
    );
}

fn signed_bundle(bundle: &Path, id: &str, version: i32) {
    unsigned_bundle(bundle, id, version);
    sign(bundle);
}

/// A zip of `bundle` as a release is made.
fn zip_of(bundle: &Path) -> Vec<u8> {
    let zip = bundle.with_extension("zip");
    run(
        "/usr/bin/ditto",
        &[
            "-c".as_ref(),
            "-k".as_ref(),
            "--keepParent".as_ref(),
            bundle.as_os_str(),
            zip.as_os_str(),
        ],
    );
    let bytes = std::fs::read(&zip).unwrap();
    std::fs::remove_file(zip).unwrap();
    bytes
}

/// What the program of `bundle` exits with.
fn version_of(bundle: &Path) -> i32 {
    Command::new(executable(bundle))
        .status()
        .unwrap()
        .code()
        .expect("the program was not killed")
}

fn offer_of(zip: &[u8]) -> Offer {
    Offer {
        version: Version::parse("9.0.0").unwrap(),
        notes: None,
        app: Download::new("https://example.com/app.zip", sha256_hex(zip))
            .with_size(Some(zip.len() as u64)),
        engine: None,
        extras: Vec::new(),
    }
}

fn files(app: &Path) -> Files {
    Files {
        app: app.to_path_buf(),
        engine: None,
        extras: Vec::new(),
    }
}

fn install_offer(app: &Path, offer: &Offer, zip: &[u8]) -> Result<(), String> {
    let fetch = |_: &str, _: usize, _: Duration| Ok(zip.to_vec());
    updater::install(offer, &files(app), &fetch)
}

fn install_zip(app: &Path, zip: &[u8]) -> Result<(), String> {
    install_offer(app, &offer_of(zip), zip)
}

/// The names in the folder of `app`.
fn beside(app: &Path) -> Vec<std::ffi::OsString> {
    let mut names: Vec<_> = std::fs::read_dir(app.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    names.sort();
    names
}

/// `app` is version 1, signed and runnable, and nothing is left beside it.
fn assert_untouched(app: &Path) {
    assert_eq!(version_of(app), 1);
    verify_signature(app).unwrap();
    assert_eq!(beside(app), [app.file_name().unwrap()]);
}

/// An installed version 1 alone in a folder, as in Applications.
fn installed(dir: &Dir, name: &str) -> PathBuf {
    let app = dir.join("apps").join(name);
    signed_bundle(&app, ID, 1);
    app
}

fn has_quarantine(path: &Path) -> bool {
    Command::new("/usr/bin/xattr")
        .args(["-p", QUARANTINE])
        .arg(path)
        .output()
        .unwrap()
        .status
        .success()
}

#[test]
fn an_update_replaces_the_bundle_and_keeps_the_old_one_aside() {
    let d = Dir::new("success");
    let app = installed(&d, NFC);
    // The release's bundle has the other composition of the same name, and a quarantine mark on
    // two of its files.
    let new = d.join("new").join(NFD);
    signed_bundle(&new, ID, 2);
    for file in [executable(&new), new.join("Contents/Info.plist")] {
        run(
            "/usr/bin/xattr",
            &[
                "-w".as_ref(),
                QUARANTINE.as_ref(),
                "0081;00000000;test;".as_ref(),
                file.as_os_str(),
            ],
        );
    }
    let zip = zip_of(&new);
    // The mark does travel in the zip, so removing it is not an idle step.
    let (archive, out) = (d.join("probe.zip"), d.join("probe"));
    std::fs::write(&archive, &zip).unwrap();
    run(
        "/usr/bin/ditto",
        &[
            "-x".as_ref(),
            "-k".as_ref(),
            archive.as_os_str(),
            out.as_os_str(),
        ],
    );
    assert!(has_quarantine(&out.join(NFD).join("Contents/Info.plist")));

    install_zip(&app, &zip).unwrap();
    assert_eq!(version_of(&app), 2);
    verify_signature(&app).unwrap();
    assert!(!has_quarantine(&executable(&app)));
    assert!(!has_quarantine(&app.join("Contents/Info.plist")));
    assert!(!has_quarantine(&app));
    let old = selfupdate::retired(&app);
    assert_eq!(version_of(&old), 1, "the old bundle waits at .old");
    assert_eq!(
        beside(&app),
        [app.file_name().unwrap(), old.file_name().unwrap()]
    );
    assert_eq!(
        crate::relaunch::target(Some(&files(&app))),
        Some(app.clone())
    );
    updater::clean_up(&files(&app));
    assert_eq!(beside(&app), [app.file_name().unwrap()]);
    assert_eq!(version_of(&app), 2);
}

#[test]
fn a_wrong_size_or_a_wrong_hash_changes_nothing() {
    let d = Dir::new("hash");
    let app = installed(&d, NFC);
    let new = d.join("new").join(NFC);
    signed_bundle(&new, ID, 2);
    let zip = zip_of(&new);

    let mut offer = offer_of(&zip);
    offer.app = offer.app.with_size(Some(zip.len() as u64 + 1));
    let e = install_offer(&app, &offer, &zip).unwrap_err();
    assert!(e.contains("bytes long"), "{e}");
    assert_untouched(&app);

    let e = install_offer(&app, &offer_of(b"something else"), &zip).unwrap_err();
    assert!(e.contains("bytes long"), "{e}");
    let mut offer = offer_of(&zip);
    offer.app.sha256 = sha256_hex(b"something else");
    let e = install_offer(&app, &offer, &zip).unwrap_err();
    assert!(e.contains("SHA-256"), "{e}");
    assert_untouched(&app);

    // A zip that is none, with the right size and hash for what it is.
    let e = install_zip(&app, b"not a zip").unwrap_err();
    assert!(e.contains("unpacked"), "{e}");
    assert_untouched(&app);
}

#[test]
fn a_bundle_of_another_application_is_refused() {
    let d = Dir::new("identifier");
    let app = installed(&d, NFC);
    let new = d.join("new").join(NFC);
    signed_bundle(&new, "com.example.other", 2);
    let e = install_zip(&app, &zip_of(&new)).unwrap_err();
    assert!(e.contains("com.example.other") && e.contains(ID), "{e}");
    assert_untouched(&app);
}

#[test]
fn an_unsigned_or_altered_bundle_is_refused() {
    let d = Dir::new("signature");
    let app = installed(&d, NFC);
    let new = d.join("new").join(NFC);
    let refused = |what: &str| {
        let e = install_zip(&app, &zip_of(&new)).unwrap_err();
        assert!(e.contains("signature"), "{what}: {e}");
        assert_untouched(&app);
        std::fs::remove_dir_all(&new).unwrap();
    };

    unsigned_bundle(&new, ID, 2);
    refused("never signed as a bundle");

    signed_bundle(&new, ID, 2);
    std::fs::write(
        new.join("Contents/Resources/s\u{f6}zl\u{fc}k.txt"),
        "altered",
    )
    .unwrap();
    refused("a resource changed");

    signed_bundle(&new, ID, 2);
    std::fs::write(new.join("Contents/Resources/extra"), "added").unwrap();
    refused("a file added");

    signed_bundle(&new, ID, 2);
    let mut bytes = std::fs::read(executable(&new)).unwrap();
    let at = bytes.len() / 2;
    bytes[at] ^= 0xff;
    bytes[100] ^= 0xff;
    std::fs::write(executable(&new), bytes).unwrap();
    refused("the executable changed");
}

#[test]
fn a_zip_without_the_executable_is_refused() {
    let d = Dir::new("executable");
    let app = installed(&d, NFC);
    let new = d.join("new").join(NFC);
    unsigned_bundle(&new, ID, 2);
    std::fs::rename(executable(&new), new.join("Contents/MacOS/another")).unwrap();
    let e = install_zip(&app, &zip_of(&new)).unwrap_err();
    assert_eq!(e, NOT_OURS);
    assert_untouched(&app);
}

#[test]
fn a_renamed_bundle_is_updated_under_the_name_the_reader_gave_it() {
    let d = Dir::new("renamed");
    let app = installed(&d, "S\u{f6}zl\u{fc}k kopyas\u{131}.app");
    let new = d.join("new").join(NFD);
    signed_bundle(&new, ID, 2);
    install_zip(&app, &zip_of(&new)).unwrap();
    assert_eq!(version_of(&app), 2);
    assert_eq!(version_of(&selfupdate::retired(&app)), 1);

    // With two bundles and neither of the installed name there is no telling which is meant.
    let two = d.join("two");
    for name in ["a.app", "b.app"] {
        std::fs::create_dir_all(two.join(name)).unwrap();
    }
    assert_eq!(find_bundle(&two, "c.app".as_ref()), None);
    assert_eq!(find_bundle(&two, "b.app".as_ref()), Some(two.join("b.app")));
}

#[test]
fn a_folder_that_cannot_be_written_is_a_blocker_and_nothing_changes() {
    let d = Dir::new("readonly");
    let app = installed(&d, NFC);
    let new = d.join("new").join(NFC);
    signed_bundle(&new, ID, 2);
    let zip = zip_of(&new);
    let folder = app.parent().unwrap();
    assert_eq!(blocker(&app), None);
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o555)).unwrap();
    let found = blocker(&app);
    let result = install_zip(&app, &zip);
    // The lock cannot be made either, which refuses an installation that got past the check.
    let direct = install_as(&app, &zip, None);
    updater::clean_up(&files(&app));
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(found, Some(Blocker::FolderNotWritable));
    assert_eq!(result, Err(Blocker::FolderNotWritable.to_string()));
    assert!(direct.unwrap_err().to_string().contains("cannot be locked"));
    assert_untouched(&app);
}

#[test]
fn a_second_installer_is_refused_and_disturbs_nothing() {
    let d = Dir::new("second");
    let app = installed(&d, NFC);
    let new = d.join("new").join(NFC);
    signed_bundle(&new, ID, 2);
    let zip = zip_of(&new);

    let held = lock(&app).unwrap();
    // What the first installer is working on.
    let staged = selfupdate::staged(&app);
    std::fs::create_dir_all(staged.join("Contents")).unwrap();
    let unpacked = with_suffix(&app, ".unzip");
    std::fs::create_dir_all(&unpacked).unwrap();
    assert_eq!(install_zip(&app, &zip), Err(Refusal::Busy.to_string()));
    // A copy launched now leaves them alone too.
    updater::clean_up(&files(&app));
    assert!(staged.is_dir() && unpacked.is_dir());
    assert_eq!(version_of(&app), 1);
    drop(held);

    updater::clean_up(&files(&app));
    assert_untouched(&app);
    // A lock file a crash left behind holds nothing.
    std::fs::write(lock_path(&app).unwrap(), "").unwrap();
    install_zip(&app, &zip).unwrap();
    assert_eq!(version_of(&app), 2);
    assert!(!lock_path(&app).unwrap().exists());
}

#[test]
fn a_translocated_bundle_is_refused() {
    let d = Dir::new("translocated");
    // The temporary folder is under /var/folders, as a translocation mount is.
    let app = installed(&d, NFC);
    let moved = d.join("AppTranslocation/0000/d").join(NFC);
    std::fs::create_dir_all(moved.parent().unwrap()).unwrap();
    std::fs::rename(&app, &moved).unwrap();
    assert_eq!(blocker(&moved), Some(Blocker::Translocated), "{moved:?}");
    assert_eq!(
        install_zip(&moved, b"never fetched"),
        Err(Blocker::Translocated.to_string())
    );
    assert_untouched(&moved);
}

/// A disk image attached at a folder of the test's, detached when dropped.
struct Volume(PathBuf);

impl Volume {
    fn attach(image: &Path, at: PathBuf, options: &[&str]) -> Volume {
        std::fs::create_dir_all(&at).unwrap();
        let mut args: Vec<&OsStr> = vec!["attach".as_ref(), "-nobrowse".as_ref()];
        args.extend(options.iter().map(OsStr::new));
        args.extend(["-mountpoint".as_ref(), at.as_os_str(), image.as_os_str()]);
        hdiutil(&args);
        Volume(at)
    }
}

impl Drop for Volume {
    fn drop(&mut self) {
        _ = Command::new("/usr/bin/hdiutil")
            .args(["detach", "-force"])
            .arg(&self.0)
            .output();
    }
}

#[test]
fn a_bundle_opened_inside_its_disk_image_is_on_a_read_only_volume() {
    let d = Dir::new("dmg");
    signed_bundle(&d.join("src").join(NFC), ID, 1);
    let image = d.join("release.dmg");
    // `-ov`: a try that failed may have left a part of the image.
    hdiutil(&[
        "create".as_ref(),
        "-ov".as_ref(),
        "-srcfolder".as_ref(),
        d.join("src").as_os_str(),
        "-volname".as_ref(),
        "S\u{f6}zl\u{fc}k".as_ref(),
        "-format".as_ref(),
        "UDZO".as_ref(),
        image.as_os_str(),
    ]);
    let volume = Volume::attach(&image, d.join("mounted"), &["-readonly"]);
    let app = volume.0.join(NFC);
    assert_eq!(version_of(&app), 1);
    assert_eq!(blocker(&app), Some(Blocker::ReadOnlyVolume));
    assert_eq!(
        install_zip(&app, b"never fetched"),
        Err(Blocker::ReadOnlyVolume.to_string())
    );
}

/// Two folders, `x.app` holding "1" and its staged copy holding "2".
fn pair(folder: &Path) -> PathBuf {
    let app = folder.join("x.app");
    for (at, text) in [(app.clone(), "1"), (selfupdate::staged(&app), "2")] {
        std::fs::create_dir_all(at.join("Contents")).unwrap();
        std::fs::write(at.join("Contents/v"), text).unwrap();
    }
    app
}

fn v(app: &Path) -> String {
    std::fs::read_to_string(app.join("Contents/v")).unwrap()
}

fn assert_swapped(app: &Path) {
    assert_eq!(v(app), "2");
    assert_eq!(v(&selfupdate::retired(app)), "1");
    assert!(!selfupdate::staged(app).exists());
}

#[test]
fn the_exchange_is_one_call_with_the_two_renames_only_where_there_is_none() {
    let d = Dir::new("swap");

    // The system's call on this volume: it exchanges, and leaves both names in place.
    let app = pair(&d.join("direct"));
    sys::swap(&selfupdate::staged(&app), &app).unwrap();
    assert_eq!(
        (v(&app), v(&selfupdate::staged(&app))),
        ("2".into(), "1".into())
    );

    let app = pair(&d.join("whole"));
    swap_in(&app).unwrap();
    assert_swapped(&app);

    for code in [libc::ENOTSUP, libc::EINVAL, libc::ENOTEMPTY] {
        let app = pair(&d.join(&format!("fallback-{code}")));
        let unsupported = |_: &Path, _: &Path| Err(io::Error::from_raw_os_error(code));
        let error = swap_in_with(&app, true, unsupported).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Unsupported);
        assert_eq!(v(&app), "1");
        assert_eq!(v(&selfupdate::staged(&app)), "2");
        assert!(!selfupdate::retired(&app).exists());

        swap_in_with(&app, false, unsupported).unwrap();
        assert_swapped(&app);
    }

    // Any other failure is one: nothing moves.
    let app = pair(&d.join("denied"));
    let denied = swap_in_with(&app, false, |_, _| {
        Err(io::Error::from_raw_os_error(libc::EACCES))
    });
    assert!(denied.is_err());
    assert_eq!(
        (v(&app), v(&selfupdate::staged(&app))),
        ("1".into(), "2".into())
    );
    assert!(!selfupdate::retired(&app).exists());
}

#[test]
fn the_fat_volume_follows_the_builds_exchange_policy() {
    let d = Dir::new("fat");
    let image = d.join("fat.dmg");
    hdiutil(&[
        "create".as_ref(),
        "-ov".as_ref(),
        "-size".as_ref(),
        "10m".as_ref(),
        "-fs".as_ref(),
        "MS-DOS".as_ref(),
        "-volname".as_ref(),
        "SWAP".as_ref(),
        image.as_os_str(),
    ]);
    let volume = Volume::attach(&image, d.join("mounted"), &[]);
    let app = pair(&volume.0.join("apps"));
    let direct = sys::swap(&selfupdate::staged(&app), &app);
    let exchange_supported = match direct {
        Ok(()) => {
            sys::swap(&selfupdate::staged(&app), &app).unwrap();
            true
        }
        Err(e) => {
            assert!(no_swap_here(&e), "FAT answered {e:?}");
            // And the refused call moved nothing.
            assert_eq!(
                (v(&app), v(&selfupdate::staged(&app))),
                ("1".into(), "2".into())
            );
            false
        }
    };
    let result = swap_in(&app);
    if cfg!(feature = "exchange-required") && !exchange_supported {
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Unsupported);
        assert_eq!(v(&app), "1");
        assert_eq!(v(&selfupdate::staged(&app)), "2");
        assert!(!selfupdate::retired(&app).exists());
    } else {
        result.unwrap();
        assert_swapped(&app);
    }
}

const GUARDED_APP: updater::App = updater::App {
    name: "sozluk",
    version: "1.0.0",
    manifest_url: "https://example.com/update.txt",
    manifest_env: "MDSHARED_BUNDLE_GUARDED_TEST_MANIFEST",
    engine: None,
    extras: &[],
    uninstall_key: None,
};

fn guarded(app: &Path) -> updater::Guarded {
    updater::Guarded::new(GUARDED_APP, files(app)).unwrap()
}

fn guarded_install(session: &updater::Guarded, zip: &[u8]) -> Result<(), updater::InstallError> {
    let fetch = |_: &str, _: usize, _: Duration| Ok(zip.to_vec());
    session.install(&offer_of(zip), &fetch)
}

#[test]
fn a_guarded_session_installs_over_its_own_bundle_and_then_sees_it_changed() {
    let d = Dir::new("guarded-own");
    let app = installed(&d, NFC);
    let session = guarded(&app);
    let new = d.join("new").join(NFC);
    signed_bundle(&new, ID, 2);
    let zip = zip_of(&new);
    guarded_install(&session, &zip).unwrap();
    assert_eq!(version_of(&app), 2);
    // The bundle at the path is now the one this session put there, not the one it started
    // from: a second installation from the same old process is refused.
    assert_eq!(
        guarded_install(&session, &zip),
        Err(updater::InstallError::InstallationChanged)
    );
    session.clean_up();
    assert_eq!(beside(&app), [app.file_name().unwrap()]);
    assert_eq!(version_of(&app), 2);
}

#[test]
fn a_guarded_session_leaves_a_bundle_replaced_by_hand_while_it_ran() {
    let d = Dir::new("guarded-drag");
    let app = installed(&d, NFC);
    let session = guarded(&app);
    let download = d.join("download").join(NFC);
    signed_bundle(&download, ID, 2);
    let zip = zip_of(&download);
    // The reader drags a newer copy over it in Finder: a new folder at the same path.
    let newer = d.join("newer").join(NFC);
    signed_bundle(&newer, ID, 3);
    std::fs::rename(&app, d.join("Trash.app")).unwrap();
    std::fs::rename(&newer, &app).unwrap();
    assert_eq!(
        guarded_install(&session, &zip),
        Err(updater::InstallError::InstallationChanged)
    );
    assert_eq!(version_of(&app), 3);
    assert_eq!(beside(&app), [app.file_name().unwrap()]);
    // The ordinary installer, which knows no identity, still installs over it.
    install_zip(&app, &zip).unwrap();
    assert_eq!(version_of(&app), 2);
}

#[test]
fn a_guarded_session_leaves_a_bundle_whose_executable_was_copied_over() {
    let d = Dir::new("guarded-copy");
    let app = installed(&d, NFC);
    let session = guarded(&app);
    let newer = d.join("newer").join(NFC);
    signed_bundle(&newer, ID, 3);
    let zip = zip_of(&newer);
    // `ditto` over the contents keeps the bundle folder and writes the executable anew.
    run("/usr/bin/ditto", &[newer.as_os_str(), app.as_os_str()]);
    // Read, not run: an executable rewritten in place may be stopped by the system's cached
    // signature, which is not what this test is about.
    let resource = app.join("Contents/Resources/s\u{f6}zl\u{fc}k.txt");
    assert_eq!(std::fs::read_to_string(resource).unwrap(), "version 3");
    assert_eq!(
        guarded_install(&session, &zip),
        Err(updater::InstallError::InstallationChanged)
    );
}

#[test]
fn a_guarded_session_reports_a_held_lock_as_busy_before_downloading() {
    let d = Dir::new("guarded-busy");
    let app = installed(&d, NFC);
    let session = guarded(&app);
    let held = lock(&app).unwrap();
    let fetch = |_: &str, _: usize, _: Duration| -> Result<Vec<u8>, String> {
        panic!("nothing is downloaded while another copy installs")
    };
    let zip = b"not looked at";
    assert_eq!(
        session.install(&offer_of(zip), &fetch),
        Err(updater::InstallError::Busy)
    );
    drop(held);
    assert_untouched(&app);
}

#[test]
fn the_installer_refuses_a_bundle_other_than_the_expected_one_before_staging() {
    let d = Dir::new("expected");
    let app = installed(&d, NFC);
    let other = d.join("other").join(NFC);
    signed_bundle(&other, ID, 1);
    let new = d.join("new").join(NFC);
    signed_bundle(&new, ID, 2);
    let zip = zip_of(&new);
    let elsewhere = Identity::capture(&other, &exe_name()).unwrap();
    assert_eq!(
        install_as(&app, &zip, Some(&elsewhere)),
        Err(Refusal::Changed)
    );
    assert_untouched(&app);
    let own = Identity::capture(&app, &exe_name()).unwrap();
    install_as(&app, &zip, Some(&own)).unwrap();
    assert_eq!(version_of(&app), 2);
}

#[test]
fn a_session_without_an_executable_of_the_running_ones_name_is_changed() {
    let d = Dir::new("guarded-noexe");
    let app = installed(&d, NFC);
    std::fs::remove_file(executable(&app)).unwrap();
    assert_eq!(
        updater::Guarded::new(GUARDED_APP, files(&app)).unwrap_err(),
        updater::InstallError::InstallationChanged
    );
}

#[test]
fn a_guarded_session_begun_with_no_bundle_leaves_one_put_there_later() {
    let d = Dir::new("guarded-none");
    let app = d.join("apps").join(NFC);
    let session = guarded(&app);
    signed_bundle(&app, ID, 1);
    let new = d.join("new").join(NFC);
    signed_bundle(&new, ID, 2);
    assert_eq!(
        guarded_install(&session, &zip_of(&new)),
        Err(updater::InstallError::InstallationChanged)
    );
    assert_untouched(&app);
}

#[test]
fn a_guarded_session_reports_a_folder_made_unwritable_by_the_blockers_text() {
    let d = Dir::new("guarded-readonly");
    let app = installed(&d, NFC);
    let session = guarded(&app);
    let new = d.join("new").join(NFC);
    signed_bundle(&new, ID, 2);
    let folder = app.parent().unwrap();
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o555)).unwrap();
    let result = guarded_install(&session, &zip_of(&new));
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(
        result,
        Err(updater::InstallError::Failed(
            Blocker::FolderNotWritable.to_string()
        ))
    );
    assert_untouched(&app);
}

#[test]
fn a_retired_bundle_is_removed_before_staging_even_when_staging_fails() {
    let d = Dir::new("retired-first");
    let app = installed(&d, NFC);
    let old = selfupdate::retired(&app);
    std::fs::create_dir_all(old.join("Contents")).unwrap();
    let e = install_zip(&app, b"not a zip").unwrap_err();
    assert!(e.contains("unpacked"), "{e}");
    assert!(!old.exists());
    assert_untouched(&app);
}

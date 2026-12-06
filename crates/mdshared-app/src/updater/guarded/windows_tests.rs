use super::*;
use crate::update::{Download, Version, sha256_hex};
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::{
    atomic::{AtomicU32, Ordering},
    mpsc,
};
use std::time::Duration;

const APP: App = App {
    name: "mdtest",
    version: "1.0.0",
    manifest_url: "https://example.com/update.txt",
    manifest_env: "MDSHARED_GUARDED_TEST_MANIFEST",
    engine: Some("engine"),
    extras: &["extra"],
    uninstall_key: None,
};
const APP_URL: &str = "https://example.com/app";
const ENGINE_URL: &str = "https://example.com/engine";
const EXTRA_URL: &str = "https://example.com/extra";
const TIMEOUT: Duration = Duration::from_secs(20);

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "mdshared-guarded-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("app.exe"), b"app 1").unwrap();
        Self(dir)
    }

    fn session(&self) -> Guarded {
        open(&self.0)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        _ = fs::remove_dir_all(&self.0);
    }
}

fn open(dir: &Path) -> Guarded {
    Guarded::new(
        APP,
        Files {
            app: dir.join("app.exe"),
            engine: Some(dir.join("engine.exe")),
            extras: vec![dir.join("extra.exe")],
        },
    )
    .unwrap()
}

fn release(version: &str, app: &[u8]) -> Offer {
    Offer {
        version: Version::parse(version).unwrap(),
        notes: None,
        app: Download::new(APP_URL, sha256_hex(app)),
        engine: Some(Download::new(ENGINE_URL, sha256_hex(b"engine"))),
        extras: vec![Download::new(EXTRA_URL, sha256_hex(b"extra"))],
    }
}

fn fetch_for(url: &str, app: &[u8]) -> Result<Vec<u8>, String> {
    match url {
        APP_URL => Ok(app.to_vec()),
        ENGINE_URL => Ok(b"engine".to_vec()),
        EXTRA_URL => Ok(b"extra".to_vec()),
        _ => Err(format!("unexpected URL: {url}")),
    }
}

fn fetch(url: &str, _: usize, _: Duration) -> Result<Vec<u8>, String> {
    fetch_for(url, b"app 2")
}

fn manifest() -> String {
    manifest_for("1.0.0", b"app 1")
}

fn manifest_for(version: &str, app: &[u8]) -> String {
    let p = "windows-x86_64";
    format!(
        "manifest: 1\nversion: {version}\n{p}.asset: app.exe\n{p}.url: {APP_URL}\n\
         {p}.sha256: {}\n{p}.engine.url: {ENGINE_URL}\n{p}.engine.sha256: {}\n",
        sha256_hex(app),
        sha256_hex(b"engine")
    )
}

struct Updater {
    child: Child,
    signals: mpsc::Receiver<String>,
}

impl Updater {
    fn start(dir: &Scratch, action: &str) -> Self {
        Self::start_as(dir, action, &std::env::current_exe().unwrap())
    }

    fn start_as(dir: &Scratch, action: &str, program: &Path) -> Self {
        let mut child = Command::new(program)
            .args([
                "--exact",
                "updater::guarded::windows::tests::updater_process",
                "--ignored",
                "--nocapture",
            ])
            .env("MDSHARED_GUARDED_TEST_DIR", &dir.0)
            .env("MDSHARED_GUARDED_TEST_ACTION", action)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let (send, signals) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Some(signal) = line.strip_prefix("GUARDED: ") {
                    _ = send.send(signal.to_string());
                }
            }
        });
        Self { child, signals }
    }

    fn signal(&self, expected: &str) {
        assert_eq!(self.signals.recv_timeout(TIMEOUT).unwrap(), expected);
    }

    fn resume(&mut self) {
        writeln!(self.child.stdin.as_mut().unwrap(), "continue").unwrap();
    }

    fn finish(&mut self) {
        self.signal("done");
        assert!(self.child.wait().unwrap().success());
    }
}

impl Drop for Updater {
    fn drop(&mut self) {
        _ = self.child.kill();
        _ = self.child.wait();
    }
}

fn gate() {
    println!("GUARDED: paused");
    let mut input = String::new();
    io::stdin().read_line(&mut input).unwrap();
    assert_eq!(input.trim(), "continue");
}

#[test]
#[ignore = "spawned by the Windows updater process tests"]
fn updater_process() {
    let Some(dir) = std::env::var_os("MDSHARED_GUARDED_TEST_DIR") else {
        return;
    };
    let session = open(Path::new(&dir));
    let update = release("2.0.0", b"app 2");
    match std::env::var("MDSHARED_GUARDED_TEST_ACTION")
        .unwrap()
        .as_str()
    {
        "hold-image" => gate(),
        action @ ("hold" | "slow") => {
            let slow = action == "slow";
            let paused_url = if slow { APP_URL } else { ENGINE_URL };
            let waiting = |url: &str, cap, time| {
                if url == paused_url {
                    gate();
                }
                fetch(url, cap, time)
            };
            assert_eq!(
                session.install(&update, &waiting),
                if slow {
                    Err(InstallError::InstallationChanged)
                } else {
                    Ok(())
                }
            );
        }
        "contend" => {
            let unexpected = |_: &str, _, _| panic!("a busy updater must not download");
            assert_eq!(
                session.install(&update, &unexpected),
                Err(InstallError::Busy)
            );
            session.clean_up();
            assert!(
                !session
                    .restore_engine(manifest().as_bytes(), Platform::WindowsX64, &unexpected)
                    .unwrap()
            );
        }
        "newer" => {
            let newer = |url: &str, _, _| fetch_for(url, b"app 3");
            session
                .install(&release("3.0.0", b"app 3"), &newer)
                .unwrap();
        }
        "cli" => {
            let app = App {
                engine: None,
                extras: &[],
                ..APP
            };
            let change_during_check = |url: &str, _, _| {
                assert_eq!(
                    url, APP.manifest_url,
                    "a stale CLI must not fetch a payload"
                );
                // Replace the running test exe after the CLI has captured its identity.
                fs::rename(&session.files.app, retired(&session.files.app)).unwrap();
                fs::write(&session.files.app, b"app 3").unwrap();
                Ok(manifest_for("2.0.0", b"app 2").into_bytes())
            };
            assert_eq!(
                crate::updater::install_and_restart_guarded(&app, &change_during_check),
                1
            );
        }
        other => panic!("unknown action {other}"),
    }
    println!("GUARDED: done");
}

#[test]
fn a_second_process_gets_busy_and_its_maintenance_leaves_the_winners_stage() {
    let dir = Scratch::new();
    let mut winner = Updater::start(&dir, "hold");
    winner.signal("paused");
    let stage = staged(&dir.0.join("app.exe"));
    assert_eq!(fs::metadata(&stage).unwrap().len(), 5);
    assert!(File::options().write(true).open(&stage).is_err());
    // If cleanup ran it would also remove a retired copy of a present target.
    let old = retired(&dir.0.join("app.exe"));
    fs::write(&old, b"app 0").unwrap();
    Updater::start(&dir, "contend").finish();
    assert_eq!(fs::metadata(&stage).unwrap().len(), 5);
    assert_eq!(fs::read(&old).unwrap(), b"app 0");
    winner.resume();
    winner.finish();
    assert_eq!(fs::read(dir.0.join("app.exe")).unwrap(), b"app 2");
    assert_eq!(fs::read(dir.0.join("engine.exe")).unwrap(), b"engine");
    assert_eq!(fs::read(dir.0.join("extra.exe")).unwrap(), b"extra");
}

#[test]
fn a_killed_updater_releases_the_same_lock_file_and_the_next_install_reconciles_its_stage() {
    let dir = Scratch::new();
    let session = dir.session();
    let lock = with_suffix(&session.files.app, ".lck");
    fs::write(&lock, b"the permanent lock file").unwrap();
    let id = file_id_windows::read(&lock).unwrap();
    let mut updater = Updater::start(&dir, "hold");
    updater.signal("paused");
    assert!(fs::remove_file(&lock).is_err());
    updater.child.kill().unwrap();
    assert!(!updater.child.wait().unwrap().success());
    assert_eq!(fs::read(staged(&session.files.app)).unwrap(), b"app 2");
    let newer = |url: &str, _, _| fetch_for(url, b"app 3");
    session
        .install(&release("3.0.0", b"app 3"), &newer)
        .unwrap();
    assert!(!staged(&session.files.app).exists());
    assert_eq!(fs::read(&session.files.app).unwrap(), b"app 3");
    assert_eq!(file_id_windows::read(&lock), Some(id));
    assert_eq!(fs::read(&lock).unwrap(), b"the permanent lock file");
}

#[test]
fn a_slow_downloader_leaves_a_newer_installation_in_place() {
    let dir = Scratch::new();
    let mut slow = Updater::start(&dir, "slow");
    slow.signal("paused");
    Updater::start(&dir, "newer").finish();
    slow.resume();
    slow.finish();
    assert_eq!(fs::read(dir.0.join("app.exe")).unwrap(), b"app 3");
    assert!(!staged(&dir.0.join("app.exe")).exists());
}

#[test]
fn the_cli_keeps_the_installation_it_identified_before_checking_the_manifest() {
    let dir = Scratch::new();
    let app = dir.0.join("app.exe");
    fs::copy(std::env::current_exe().unwrap(), &app).unwrap();
    Updater::start_as(&dir, "cli", &app).finish();
    assert_eq!(fs::read(&app).unwrap(), b"app 3");
    assert!(retired(&app).exists());
    assert!(!staged(&app).exists());
}

#[test]
fn a_stage_excludes_a_second_writer_from_the_first_byte() {
    let dir = Scratch::new();
    let stage = staged(&dir.0.join("app.exe"));
    let mut file = create_stage(&stage).unwrap();
    assert!(File::options().write(true).open(&stage).is_err());
    file.write_all(b"stage").unwrap();
    file.sync_all().unwrap();
    drop(file);
    assert_eq!(
        create_stage(&stage).unwrap_err().kind(),
        ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read(&stage).unwrap(), b"stage");
}

#[test]
fn reconciliation_keeps_directories_links_and_backups_of_missing_targets() {
    let dir = Scratch::new();
    let session = dir.session();
    let engine = session.files.engine.as_ref().unwrap();
    let engine_old = retired(engine);
    fs::write(&engine_old, b"previous engine").unwrap();
    fs::write(staged(engine), b"partial engine").unwrap();
    session.clean_up();
    assert!(!staged(engine).exists());
    assert_eq!(fs::read(&engine_old).unwrap(), b"previous engine");

    let stage = staged(&session.files.app);
    fs::create_dir(&stage).unwrap();
    let keep = stage.join("keep.txt");
    fs::write(&keep, b"keep").unwrap();
    let update = release("2.0.0", b"app 2");
    session.clean_up();
    assert!(matches!(
        session.install(&update, &fetch),
        Err(InstallError::Failed(_))
    ));
    assert_eq!(fs::read(&keep).unwrap(), b"keep");
    fs::remove_file(keep).unwrap();
    fs::remove_dir(&stage).unwrap();

    // Symlink creation is available to administrators and with Windows Developer Mode on.
    match std::os::windows::fs::symlink_file(&engine_old, &stage) {
        Ok(()) => {
            session.clean_up();
            assert!(matches!(
                session.install(&update, &fetch),
                Err(InstallError::Failed(_))
            ));
            assert!(fs::symlink_metadata(&stage).unwrap().is_symlink());
            assert_eq!(fs::read(&engine_old).unwrap(), b"previous engine");
            fs::remove_file(&stage).unwrap();
        }
        Err(e) if e.raw_os_error() == Some(1314) => {}
        Err(e) => panic!("could not create fixture link: {e}"),
    }
    session.install(&update, &fetch).unwrap();
    assert_eq!(fs::read(engine).unwrap(), b"engine");
    assert_eq!(fs::read(engine_old).unwrap(), b"previous engine");
}

#[test]
fn a_restore_rechecks_for_a_missing_companion_after_downloading() {
    let dir = Scratch::new();
    let session = dir.session();
    let engine = session.files.engine.as_ref().unwrap();
    fs::write(retired(engine), b"previous engine").unwrap();
    let bytes = manifest();
    let restore =
        |fetch: Fetch| session.restore_engine(bytes.as_bytes(), Platform::WindowsX64, fetch);
    let other = |url: &str, _, _| {
        assert!(
            open(&dir.0)
                .restore_engine(bytes.as_bytes(), Platform::WindowsX64, &fetch)
                .unwrap()
        );
        assert_eq!(fs::read(engine).unwrap(), b"engine");
        fs::write(engine, b"now present").unwrap();
        fetch_for(url, b"app 2")
    };
    assert_eq!(restore(&other), Ok(false));
    assert_eq!(fs::read(engine).unwrap(), b"now present");
    assert_eq!(fs::read(retired(engine)).unwrap(), b"previous engine");
}

#[test]
fn a_failed_swap_restores_the_main_file_and_keeps_a_missing_companions_backup() {
    let dir = Scratch::new();
    let session = dir.session();
    let engine = session.files.engine.as_ref().unwrap();
    fs::write(retired(engine), b"previous engine").unwrap();
    let extra = &session.files.extras[0];
    fs::write(extra, b"extra 1").unwrap();
    // The last target cannot be renamed. By then the earlier two have been swapped.
    let deny_rename = File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .open(extra)
        .unwrap();
    assert!(matches!(
        session.install(&release("2.0.0", b"app 2"), &fetch),
        Err(InstallError::Failed(_))
    ));
    drop(deny_rename);
    assert_eq!(fs::read(&session.files.app).unwrap(), b"app 1");
    assert_eq!(fs::read(extra).unwrap(), b"extra 1");
    assert!(!engine.exists());
    assert_eq!(fs::read(retired(engine)).unwrap(), b"previous engine");
    assert!(
        session
            .files
            .targets()
            .iter()
            .all(|target| !staged(target).exists())
    );
}

#[test]
fn a_guarded_update_can_roll_back_and_then_replace_a_running_image_and_its_companions() {
    let dir = Scratch::new();
    let app = dir.0.join("app.exe");
    let original = fs::read(std::env::current_exe().unwrap()).unwrap();
    fs::write(&app, &original).unwrap();
    let mut replacement = original.clone();
    replacement.push(0xA5);
    let mut running = Updater::start_as(&dir, "hold-image", &app);
    running.signal("paused");

    let session = dir.session();
    let engine = session.files.engine.as_ref().unwrap();
    let extra = &session.files.extras[0];
    fs::write(engine, b"engine 1").unwrap();
    fs::write(extra, b"extra 1").unwrap();
    let deny_rename = File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .open(extra)
        .unwrap();
    let offer = release("2.0.0", &replacement);
    let fetch = |url: &str, _, _| fetch_for(url, &replacement);
    assert!(matches!(
        session.install(&offer, &fetch),
        Err(InstallError::Failed(_))
    ));
    assert!(fs::read(&app).unwrap() == original);
    assert_eq!(fs::read(engine).unwrap(), b"engine 1");
    assert!(!retired(&app).exists());
    assert!(!retired(engine).exists());
    assert!(running.child.try_wait().unwrap().is_none());

    drop(deny_rename);
    session.install(&offer, &fetch).unwrap();
    assert!(fs::read(&app).unwrap() == replacement);
    assert!(fs::read(retired(&app)).unwrap() == original);
    assert_eq!(fs::read(engine).unwrap(), b"engine");
    assert_eq!(fs::read(retired(engine)).unwrap(), b"engine 1");
    assert_eq!(fs::read(extra).unwrap(), b"extra");
    assert_eq!(fs::read(retired(extra)).unwrap(), b"extra 1");
    let mut restarted = Updater::start_as(&dir, "hold-image", &app);
    restarted.signal("paused");
    restarted.resume();
    restarted.finish();
    running.resume();
    running.finish();
    dir.session().clean_up();
    assert!(!retired(&app).exists());
}

#[test]
fn a_lock_the_account_cannot_write_requires_the_installer() {
    let dir = Scratch::new();
    let session = dir.session();
    let lock = with_suffix(&session.files.app, ".lck");
    fs::write(&lock, b"lock").unwrap();
    let original = fs::metadata(&lock).unwrap().permissions();
    let mut readonly = original.clone();
    readonly.set_readonly(true);
    fs::set_permissions(&lock, readonly).unwrap();
    let result = session.install(&release("2.0.0", b"app 2"), &fetch);
    fs::set_permissions(&lock, original).unwrap();
    assert_eq!(result, Err(InstallError::InstallerRequired));
    assert_eq!(fs::read(&session.files.app).unwrap(), b"app 1");
}

#[test]
fn launch_and_install_threads_post_results_to_the_shared_update_bar() {
    use crate::updater::{Event, Stage, Updates};

    let dir = Scratch::new();
    let session = dir.session();
    let stage = staged(&session.files.app);
    fs::write(&stage, b"stale").unwrap();
    let (send, recv) = mpsc::channel();
    session.spawn_at_launch(
        true,
        |url, size, time| {
            if url == APP.manifest_url {
                Ok(manifest().into_bytes())
            } else {
                fetch(url, size, time)
            }
        },
        move |event| send.send(event).unwrap(),
    );
    assert!(matches!(
        recv.recv_timeout(TIMEOUT).unwrap(),
        Event::Checked {
            manual: false,
            result: Ok(None)
        }
    ));
    assert!(!stage.exists());
    assert!(session.files.engine.as_ref().unwrap().exists());

    let offer = release("2.0.0", b"app 2");
    let mut updates = Updates::default();
    updates.checked(&APP, true, Ok(Some(offer.clone())));
    updates.begin().unwrap();
    let lock = acquire(&session.files.app).unwrap();
    let (send, recv) = mpsc::channel();
    session.spawn_install(offer.clone(), fetch, move |result| {
        send.send(result).unwrap()
    });
    let result = recv.recv_timeout(TIMEOUT).unwrap();
    assert_eq!(result, Err(InstallError::Busy));
    assert_eq!(
        updates.finished_guarded(&APP, result),
        Some(InstallError::Busy.to_string())
    );
    assert_eq!(updates.stage(), &Stage::Available(offer));
    drop(lock);
    let (send, recv) = mpsc::channel();
    session.spawn_install(updates.begin().unwrap(), fetch, move |result| {
        send.send(result).unwrap()
    });
    let result = recv.recv_timeout(TIMEOUT).unwrap();
    assert_eq!(result, Ok(()));
    assert_eq!(updates.finished_guarded(&APP, result), None);
    assert_eq!(
        updates.stage(),
        &Stage::Installed(Version::parse("2.0.0").unwrap())
    );
}

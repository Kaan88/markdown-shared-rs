//! The tests start real programs in real pseudo-terminals: `cmd.exe` on Windows, `sh` on Unix
//! (run by CI on Linux and macOS only). The parts that are plain arithmetic (quoting, the
//! environment block, finding a program) are tested without one.

use super::*;

#[test]
fn a_command_is_a_plain_value_built_in_order() {
    let c = Command::new("prog")
        .arg("a")
        .args(["b", "c"])
        .cwd("dir")
        .env("K", "v")
        .env_remove("GONE");
    assert_eq!(c.program(), "prog");
    assert_eq!(c.args, ["a", "b", "c"]);
    assert_eq!(c.cwd.as_deref(), Some(Path::new("dir")));
    assert_eq!(c.env.len(), 2);
    assert_eq!(c.env[1], (OsString::from("GONE"), None));
    assert_eq!(c.clone(), c);
}

#[test]
fn only_exit_code_zero_is_success() {
    assert!(
        Exit {
            code: Some(0),
            signal: None
        }
        .success()
    );
    assert!(
        !Exit {
            code: Some(1),
            signal: None
        }
        .success()
    );
    assert!(
        !Exit {
            code: None,
            signal: Some(9)
        }
        .success()
    );
}

#[test]
fn a_program_that_is_not_there_is_not_found() {
    let e = Pty::spawn(&Command::new("no-such-program-4f1c9"), 80, 24, || {}).unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::NotFound);
    let e = Pty::spawn(&Command::new(""), 80, 24, || {}).unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::NotFound);
}

#[cfg(windows)]
mod on_windows {
    use super::super::windows::{command_line, env_block, environment, quoted, resolve};
    use super::*;
    use std::sync::mpsc::{Receiver, channel};
    use std::time::{Duration, Instant};

    const LIMIT: Duration = Duration::from_secs(30);

    /// Removes its folders when dropped, also when the test fails, for a folder that must not
    /// stay behind (one made in the crate's own folder).
    struct RemoveOnDrop(Vec<PathBuf>);

    impl Drop for RemoveOnDrop {
        fn drop(&mut self) {
            for dir in &self.0 {
                let _ = std::fs::remove_dir_all(dir);
            }
        }
    }

    /// A new, empty folder in the system's temporary folder, named for the test and the run.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mds-pty-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Starts a command and gives the terminal with the receiving end of its wakes.
    fn start(command: Command) -> (Pty, Receiver<()>) {
        let (tx, rx) = channel();
        let tx = Mutex::new(tx);
        let pty = Pty::spawn(&command, 80, 24, move || {
            let _ = tx.lock().unwrap().send(());
        })
        .expect("the command starts");
        (pty, rx)
    }

    /// Runs until the program has ended and gives all it wrote, as text, and how it ended.
    /// `on_output` sees the text so far after every batch and may write to the program.
    fn finish(
        mut pty: Pty,
        wakes: Receiver<()>,
        mut on_output: impl FnMut(&Pty, &str),
    ) -> (String, Exit) {
        let began = Instant::now();
        let mut all = Vec::new();
        loop {
            let _ = wakes.recv_timeout(Duration::from_millis(200));
            let batch = pty.take_output();
            if !batch.is_empty() {
                all.extend(batch);
                on_output(&pty, &String::from_utf8_lossy(&all));
            }
            if let Some(exit) = pty.exit() {
                return (String::from_utf8_lossy(&all).into_owned(), exit);
            }
            assert!(
                began.elapsed() < LIMIT,
                "the program did not end; output so far: {:?}",
                String::from_utf8_lossy(&all)
            );
        }
    }

    fn cmd(script: &str) -> Command {
        Command::new("cmd.exe").args(["/d", "/c", script])
    }

    #[test]
    fn what_a_program_prints_comes_back_and_its_end_is_told_after_it() {
        let (pty, wakes) = start(cmd("echo hello from the other side"));
        assert!(pty.pid() > 0);
        let (text, exit) = finish(pty, wakes, |_, _| {});
        assert!(text.contains("hello from the other side"), "{text:?}");
        assert!(exit.success());
        assert_eq!(exit.signal, None);
    }

    #[test]
    fn the_exit_code_is_the_programs() {
        let (pty, wakes) = start(cmd("exit 7"));
        let (_, exit) = finish(pty, wakes, |_, _| {});
        assert_eq!(exit.code, Some(7));
        assert!(!exit.success());
    }

    #[test]
    fn what_is_written_reaches_the_program_as_typed_keys() {
        let (pty, wakes) = start(cmd("set /p X=name? & call echo got [%X%]"));
        let mut sent = false;
        let (text, exit) = finish(pty, wakes, |pty, text| {
            if !sent && text.contains("name?") {
                sent = true;
                pty.write(b"").unwrap();
                pty.write(b"pty\r").unwrap();
            }
        });
        assert!(sent, "the prompt never came: {text:?}");
        assert!(text.contains("got [pty]"), "{text:?}");
        assert!(exit.success());
    }

    #[test]
    fn the_environment_and_the_folder_are_the_commands() {
        let dir = std::env::temp_dir();
        let c = cmd("echo [%MDS_PTY_SET%][%MDS_PTY_GONE%] & cd")
            .cwd(&dir)
            .env("MDS_PTY_SET", "yes");
        // SAFETY: no other thread of the tests reads or writes this variable.
        unsafe { std::env::set_var("MDS_PTY_GONE", "still here") };
        let (pty, wakes) = start(c.env_remove("mds_pty_gone"));
        let (text, _) = finish(pty, wakes, |_, _| {});
        // An unset variable is left as its own name by cmd's echo.
        assert!(text.contains("[yes][%MDS_PTY_GONE%]"), "{text:?}");
        let folder = dir.file_name().unwrap().to_string_lossy().to_lowercase();
        assert!(text.to_lowercase().contains(&folder), "{text:?}");
    }

    #[test]
    fn the_program_sees_the_size_and_a_new_one() {
        let (tx, wakes) = channel();
        let tx = Mutex::new(tx);
        let mut pty = Pty::spawn(
            &cmd("mode con & pause >nul & mode con"),
            97,
            31,
            move || {
                let _ = tx.lock().unwrap().send(());
            },
        )
        .unwrap();
        assert_eq!(pty.size(), (97, 31));
        let began = Instant::now();
        let mut all = String::new();
        let mut resized = false;
        loop {
            let _ = wakes.recv_timeout(Duration::from_millis(200));
            all.push_str(&String::from_utf8_lossy(&pty.take_output()));
            // `mode con` prints "Columns:" and the number; the first report ends before the
            // pause.
            if !resized && all.contains("97") && all.contains("31") {
                resized = true;
                pty.resize(97, 31).unwrap();
                pty.resize(0, 0).unwrap();
                assert_eq!(pty.size(), (1, 1));
                pty.resize(113, 37).unwrap();
                assert_eq!(pty.size(), (113, 37));
                pty.write(b" ").unwrap();
            }
            if pty.exit().is_some() {
                break;
            }
            assert!(began.elapsed() < LIMIT, "no end; output so far: {all:?}");
        }
        assert!(resized, "the first size never showed: {all:?}");
        assert!(all.contains("113") && all.contains("37"), "{all:?}");
        assert!(
            pty.resize(80, 24).is_err(),
            "a closed terminal cannot be resized"
        );
    }

    #[test]
    fn a_killed_program_ends_and_killing_twice_is_nothing() {
        let (pty, wakes) = start(cmd("pause"));
        assert!(pty.running());
        pty.kill().unwrap();
        let (_, exit) = finish(pty, wakes, |pty, _| {
            let _ = pty.kill();
        });
        assert_eq!(exit.code, Some(1));
    }

    #[test]
    fn dropping_the_terminal_ends_the_program() {
        let (pty, _wakes) = start(cmd("pause"));
        let pid = pty.pid();
        drop(pty);
        let began = Instant::now();
        while process_exists(pid) {
            assert!(began.elapsed() < LIMIT, "the program outlived its terminal");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn dropping_the_terminal_returns_at_once_and_ends_a_child_that_shares_the_console() {
        // PowerShell starts `cmd.exe` in `pause` on the same console and prints its id; then
        // both wait. Dropping the terminal must not wait for either, and must end both.
        let script = "$c = Start-Process cmd.exe -ArgumentList '/d','/c','pause' \
                      -NoNewWindow -PassThru; Write-Output \"child=$($c.Id).\"; Start-Sleep 600";
        let (mut pty, wakes) = start(Command::new("powershell.exe").args([
            "-NoLogo",
            "-NoProfile",
            "-Command",
            script,
        ]));
        let began = Instant::now();
        let mut all = String::new();
        let child: u32 = loop {
            let _ = wakes.recv_timeout(Duration::from_millis(200));
            all.push_str(&String::from_utf8_lossy(&pty.take_output()));
            let found = all.split("child=").nth(1).and_then(|rest| {
                let digits = rest.split('.').next()?;
                digits.trim().parse().ok().filter(|_| rest.contains('.'))
            });
            if let Some(pid) = found {
                break pid;
            }
            assert!(
                began.elapsed() < LIMIT,
                "no child id; output so far: {all:?}"
            );
        };
        let pid = pty.pid();
        assert!(process_exists(pid) && process_exists(child));

        let dropping = Instant::now();
        drop(pty);
        assert!(
            dropping.elapsed() < Duration::from_secs(5),
            "the drop waited {:?}",
            dropping.elapsed()
        );
        let began = Instant::now();
        while process_exists(pid) || process_exists(child) {
            assert!(began.elapsed() < LIMIT, "a program outlived its terminal");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn process_exists(pid: u32) -> bool {
        let out = std::process::Command::new("tasklist")
            .args(["/fo", "csv", "/nh", "/fi", &format!("PID eq {pid}")])
            .output();
        out.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains(&format!("\"{pid}\"")))
    }

    #[test]
    fn a_flood_of_output_is_held_at_the_high_water_mark_and_all_of_it_arrives() {
        // About 9 MB: more than twice the mark. Nothing is taken for a while, then all of it.
        let (mut pty, wakes) = start(cmd(
            "for /L %i in (1,1,60000) do @echo line %i of a long, long run of output that fills the buffer up to its mark",
        ));
        std::thread::sleep(Duration::from_millis(1500));
        let held = pty.shared.lock().out.len();
        assert!(held <= HIGH_WATER + 64 * 1024, "{held} bytes were kept");
        let began = Instant::now();
        let mut all = Vec::new();
        loop {
            let _ = wakes.recv_timeout(Duration::from_millis(200));
            all.extend(pty.take_output());
            if pty.exit().is_some() {
                break;
            }
            assert!(
                began.elapsed() < Duration::from_secs(120),
                "the flood did not end"
            );
        }
        let text = String::from_utf8_lossy(&all);
        assert!(text.contains("line 1 of"), "the start is missing");
        assert!(text.contains("line 60000 of"), "the end is missing");
    }

    #[test]
    fn a_screen_on_the_other_side_shows_what_the_program_wrote() {
        use mdshared_term::Screen;
        let (mut pty, wakes) = start(cmd("echo first & echo second"));
        let mut screen = Screen::new(80, 24, 100);
        let began = Instant::now();
        loop {
            let _ = wakes.recv_timeout(Duration::from_millis(200));
            screen.feed(&pty.take_output());
            pty.write(&screen.take_reply()).unwrap_or(());
            if pty.exit().is_some() {
                break;
            }
            assert!(began.elapsed() < LIMIT);
        }
        let rows: Vec<String> = (0..24).map(|r| screen.row_text(r)).collect();
        assert!(rows.iter().any(|r| r.trim() == "first"), "{rows:?}");
        assert!(rows.iter().any(|r| r.trim() == "second"), "{rows:?}");
    }

    #[test]
    fn a_batch_file_runs_through_the_shell_and_unsafe_arguments_are_refused() {
        let dir = std::env::temp_dir().join(format!("mds-pty-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("say it.cmd");
        std::fs::write(&file, "@echo off\r\necho said [%~1] [%~2]\r\n").unwrap();
        let (pty, wakes) = start(Command::new(&file).args(["one two", "three"]));
        let (text, exit) = finish(pty, wakes, |_, _| {});
        assert!(text.contains("said [one two] [three]"), "{text:?}");
        assert!(exit.success());
        for bad in ["a\"b", "100%", "two\nlines"] {
            let e = Pty::spawn(&Command::new(&file).arg(bad), 80, 24, || {}).unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::InvalidInput, "{bad:?}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_batch_file_named_with_trailing_spaces_or_dots_still_runs_through_the_shell() {
        // Windows drops a name's trailing spaces and dots when it opens the file, and starts a
        // batch file through `cmd.exe` whatever it was called: unless it is known for one here,
        // its arguments get the C runtime's quoting, which `cmd.exe` does not read, and an `&`
        // in one runs a command of its own.
        let dir = std::env::temp_dir().join(format!("mds-pty-trail-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("t.cmd"), "@echo off\r\necho said [%1]\r\n").unwrap();
        for name in ["t.cmd ", "t.cmd. .", "t.cmd."] {
            let command = Command::new(dir.join(name)).arg("x&echo INJ_ECTED");
            let (pty, wakes) = start(command);
            let (text, exit) = finish(pty, wakes, |_, _| {});
            assert!(
                text.contains("said [\"x&echo INJ_ECTED\"]"),
                "{name:?}: {text:?}"
            );
            assert_eq!(text.matches("INJ_ECTED").count(), 1, "{name:?}: {text:?}");
            assert!(exit.success(), "{name:?}");
            let e = Pty::spawn(&Command::new(dir.join(name)).arg("100%"), 80, 24, || {});
            assert_eq!(
                e.unwrap_err().kind(),
                io::ErrorKind::InvalidInput,
                "{name:?}"
            );
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_nul_inside_an_argument_is_refused() {
        let e = Pty::spawn(&Command::new("cmd.exe").arg("a\0b"), 80, 24, || {}).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn arguments_are_quoted_as_the_c_runtime_reads_them_back() {
        assert_eq!(quoted(&["prog", "plain", "-x=1"]), "prog plain -x=1");
        assert_eq!(quoted(&["a b"]), "\"a b\"");
        assert_eq!(quoted(&[""]), "\"\"");
        assert_eq!(quoted(&["tab\there"]), "\"tab\there\"");
        assert_eq!(quoted(&["say \"hi\""]), "\"say \\\"hi\\\"\"");
        // Backslashes are literal unless a quote follows them.
        assert_eq!(quoted(&["C:\\dir\\file"]), "C:\\dir\\file");
        assert_eq!(quoted(&["C:\\my dir\\"]), "\"C:\\my dir\\\\\"");
        assert_eq!(quoted(&["a\\\"b"]), "\"a\\\\\\\"b\"");
    }

    #[test]
    fn the_environment_block_is_sorted_changed_and_doubly_ended() {
        let changes = vec![
            (OsString::from("zz_mds_new"), Some(OsString::from("1"))),
            (OsString::from("PATH"), Some(OsString::from("C:\\only"))),
            (OsString::from("Zz_Mds_New"), Some(OsString::from("2"))),
            (OsString::from("SystemRoot"), None),
        ];
        let env = environment(&changes);
        assert_eq!(env["PATH"].1, "C:\\only");
        // Names differ only by case: the later one wins, with its own spelling.
        assert_eq!(
            env["ZZ_MDS_NEW"],
            (OsString::from("Zz_Mds_New"), OsString::from("2"))
        );
        assert!(!env.contains_key("SYSTEMROOT"));
        let block = env_block(&env).unwrap();
        assert_eq!(&block[block.len() - 2..], [0, 0]);
        let text = String::from_utf16_lossy(&block);
        let names: Vec<String> = text
            .split('\0')
            .filter(|s| !s.is_empty())
            .map(|s| s.split('=').next().unwrap_or_default().to_uppercase())
            .collect();
        let mut sorted = names.clone();
        sorted.sort();
        // Not assert_eq: a failure must not print the caller's environment.
        assert!(names == sorted, "the names are not in order");
        assert_eq!(env_block(&Default::default()).unwrap(), [0, 0]);
    }

    #[test]
    fn a_program_is_found_by_name_on_the_path_with_the_usual_extensions() {
        let dir = std::env::temp_dir().join(format!("mds-pty-resolve-{}", std::process::id()));
        let sub = dir.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(dir.join("tool.cmd"), "").unwrap();
        std::fs::write(dir.join("tool.exe"), "").unwrap();
        std::fs::write(sub.join("other.bat"), "").unwrap();
        std::fs::write(dir.join("readme.txt"), "").unwrap();
        let path = std::env::join_paths([dir.join("missing"), dir.clone(), sub.clone()]).unwrap();
        let find = |name: &str, cwd: Option<&Path>| resolve(OsStr::new(name), &path, cwd);
        assert_eq!(find("tool", None).unwrap(), dir.join("tool.exe"));
        assert_eq!(find("tool.cmd", None).unwrap(), dir.join("tool.cmd"));
        assert_eq!(find("other", None).unwrap(), sub.join("other.bat"));
        assert_eq!(find("readme.txt", None).unwrap(), dir.join("readme.txt"));
        assert_eq!(
            find("nothing", None).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        // With a folder in the name the path is not searched.
        assert_eq!(
            find("sub\\other", Some(&dir)).unwrap(),
            sub.join("other.bat")
        );
        assert_eq!(
            find("sub\\tool", Some(&dir)).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        assert_eq!(
            find(dir.join("tool").to_str().unwrap(), None).unwrap(),
            dir.join("tool.exe")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_batch_file_whose_path_cmd_would_expand_is_refused() {
        // `cmd.exe` expands `%NAME%` inside its quotes too. Run as it stood, this path became
        // `...\elsewhere\run.cmd`: another file than the one that was found.
        let dir = scratch("expand");
        let named = dir.join("%MDS_PTY_EXPAND%");
        let other = dir.join("elsewhere");
        std::fs::create_dir_all(&named).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(named.join("run.cmd"), "@echo ran the named file\r\n").unwrap();
        std::fs::write(other.join("run.cmd"), "@echo ran another file\r\n").unwrap();
        for command in [
            Command::new(named.join("run.cmd")),
            // Found on the path, the folder is part of the file's name all the same.
            Command::new("run").env("PATH", &named),
        ] {
            let command = command.env("MDS_PTY_EXPAND", "elsewhere");
            let e = Pty::spawn(&command, 80, 24, || {}).unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::InvalidInput, "{command:?}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_batch_file_found_through_a_relative_path_entry_runs_by_its_full_path() {
        // The tests run in the crate's folder, where the relative `PATH` entry is looked up.
        // `cmd.exe` was given the relative name and read it from the program's own folder,
        // where a file of the same name ran instead.
        let name = format!("mds-pty-relative-{}", std::process::id());
        let here = std::env::current_dir().unwrap().join(&name);
        let there = scratch("relative-cwd");
        let _remove = RemoveOnDrop(vec![here.clone(), there.clone()]);
        std::fs::create_dir_all(&here).unwrap();
        std::fs::create_dir_all(there.join(&name)).unwrap();
        std::fs::write(here.join("probe.cmd"), "@echo ran the file on the path\r\n").unwrap();
        std::fs::write(
            there.join(&name).join("probe.cmd"),
            "@echo ran a file under the folder\r\n",
        )
        .unwrap();
        let command = Command::new("probe").env("PATH", &name).cwd(&there);
        let (pty, wakes) = start(command.clone());
        let (text, exit) = finish(pty, wakes, |_, _| {});
        assert!(text.contains("ran the file on the path"), "{text:?}");
        assert!(!text.contains("under the folder"), "{text:?}");
        assert!(exit.success());
        let (_, line) = command_line(&command, &environment(&command.env)).unwrap();
        let line = String::from_utf16_lossy(&line);
        assert!(
            line.contains(&*here.join("probe.cmd").to_string_lossy()),
            "{line}"
        );
    }

    #[test]
    fn a_batch_file_runs_through_the_systems_cmd_whatever_the_environment_names() {
        // `COMSPEC` and `PATH` are the program's environment, which an application may let a
        // project set; neither chooses the interpreter. Here both name `hostname.exe`, which
        // does not run the file.
        let dir = scratch("shell");
        let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        let other = system.join("hostname.exe");
        std::fs::copy(&other, dir.join("cmd.exe")).unwrap();
        let script = dir.join("probe.cmd");
        std::fs::write(&script, "@echo ran through the shell\r\n").unwrap();
        for command in [
            Command::new(&script).env("COMSPEC", &other),
            Command::new(&script)
                .env_remove("COMSPEC")
                .env("PATH", &dir),
        ] {
            let (pty, wakes) = start(command.clone());
            let (text, exit) = finish(pty, wakes, |_, _| {});
            assert!(text.contains("ran through the shell"), "{text:?}");
            assert!(exit.success());
            let (application, _) = command_line(&command, &environment(&command.env)).unwrap();
            assert!(
                application
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&system.join("cmd.exe").to_string_lossy()),
                "{application:?}"
            );
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_batch_files_shell_skips_autorun_and_keeps_delayed_expansion_off() {
        // With delayed expansion on (a registry setting, off by default) `cmd.exe` would read
        // `!NAME!` as a variable, in an argument and in the file's own path; `/v:off` keeps it
        // off whatever the registry says. The folder's `!...!` would then name no variable and
        // vanish, and the argument would come back changed. The extension's case is no matter.
        let dir = scratch("delayed").join(format!("bang!{}!", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("Probe.CMD");
        std::fs::write(&script, "@echo off\r\necho said [%~1]\r\n").unwrap();
        let command = Command::new(&script)
            .arg("!MDS_PTY_BANG!")
            .env("MDS_PTY_BANG", "changed");
        let (_, line) = command_line(&command, &environment(&command.env)).unwrap();
        let line = String::from_utf16_lossy(&line);
        assert!(line.starts_with("cmd.exe /d /v:off /s /c \"\""), "{line}");
        let (pty, wakes) = start(command);
        let (text, exit) = finish(pty, wakes, |_, _| {});
        assert!(text.contains("said [!MDS_PTY_BANG!]"), "{text:?}");
        assert!(exit.success());
        std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_verbatim_batch_name_with_trailing_spaces_or_dots_is_refused() {
        // Under `\\?\` trailing spaces and dots are part of the name: `v.cmd.` is a file of its
        // own beside `v.cmd`, and the name without them, which `cmd.exe` would be given, is
        // the other file.
        let dir = scratch("verbatim");
        let verbatim = |name: &str| PathBuf::from(format!(r"\\?\{}\{name}", dir.display()));
        std::fs::write(verbatim("v.cmd"), "@echo the plain name\r\n").unwrap();
        for name in ["v.cmd.", "v.cmd ", "v.cmd. ."] {
            std::fs::write(verbatim(name), "@echo the name with its ending\r\n").unwrap();
            let e = Pty::spawn(&Command::new(verbatim(name)), 80, 24, || {}).unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::InvalidInput, "{name:?}");
            std::fs::remove_file(verbatim(name)).unwrap();
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_name_with_an_extension_is_never_tried_as_a_batch_file_but_may_be_an_exe() {
        // `tool.exe` is absent; `tool.exe.cmd` and `tool.exe.bat` beside it are not what was
        // named, and would run a batch file where a program was asked for.
        let dir = scratch("named-extension");
        std::fs::write(dir.join("tool.exe.cmd"), "").unwrap();
        std::fs::write(dir.join("tool.exe.bat"), "").unwrap();
        std::fs::write(dir.join("python3.12.exe"), "").unwrap();
        std::fs::write(dir.join("cl.v2.com"), "").unwrap();
        let path = dir.clone().into_os_string();
        for name in [OsString::from("tool.exe"), dir.join("tool.exe").into()] {
            let e = resolve(&name, &path, None).unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::NotFound, "{name:?}");
        }
        // A versioned name is still found with `.exe` or `.com` added, on the path and by
        // folder.
        for (name, file) in [("python3.12", "python3.12.exe"), ("cl.v2", "cl.v2.com")] {
            assert_eq!(
                resolve(OsStr::new(name), &path, None).unwrap(),
                dir.join(file)
            );
            assert_eq!(
                resolve(dir.join(name).as_os_str(), &path, None).unwrap(),
                dir.join(file)
            );
        }
        // Without an extension the usual ones are still tried.
        std::fs::write(dir.join("tool.cmd"), "").unwrap();
        assert_eq!(
            resolve(OsStr::new("tool"), &path, None).unwrap(),
            dir.join("tool.cmd")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_batch_file_named_by_its_data_stream_is_not_started_by_the_system() {
        // `t.bat::$DATA` is the file `t.bat` to the file system, but its extension is not
        // `.bat` to this crate, so its arguments would get the C runtime's quoting. Windows
        // does not start such a name as a batch file at all (error 193), which this checks.
        let dir = scratch("stream");
        std::fs::write(dir.join("t.bat"), "@echo off\r\necho said [%1]\r\n").unwrap();
        for name in ["t.bat::$DATA", "T.BAT::$Data"] {
            let command = Command::new(dir.join(name)).arg("x&echo INJ_ECTED");
            assert!(Pty::spawn(&command, 80, 24, || {}).is_err(), "{name:?}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// The Unix side with real programs (`sh`): run by CI on Linux and macOS, not on Windows.
#[cfg(unix)]
mod on_unix {
    use super::*;
    use std::sync::mpsc::{Receiver, channel};
    use std::time::{Duration, Instant};

    const LIMIT: Duration = Duration::from_secs(30);

    fn start(script: &str) -> (Pty, Receiver<()>) {
        let (tx, rx) = channel();
        let tx = Mutex::new(tx);
        let pty = Pty::spawn(
            &Command::new("sh").args(["-c", script]),
            80,
            24,
            move || {
                let _ = tx.lock().unwrap().send(());
            },
        )
        .expect("sh starts");
        (pty, rx)
    }

    /// Takes output on every wake until `exit` says the program ended; all of it, and the end.
    fn drain(pty: &mut Pty, wakes: &Receiver<()>) -> (Vec<u8>, Exit) {
        let began = Instant::now();
        let mut all = Vec::new();
        loop {
            all.extend(pty.take_output());
            if let Some(exit) = pty.exit() {
                return (all, exit);
            }
            assert!(began.elapsed() < LIMIT, "the program did not end");
            let _ = wakes.recv_timeout(Duration::from_millis(200));
        }
    }

    #[test]
    fn what_a_program_prints_comes_back_and_its_end_is_told_after_it() {
        let (mut pty, wakes) = start("printf hello; exit 3");
        let (out, exit) = drain(&mut pty, &wakes);
        assert_eq!(String::from_utf8_lossy(&out), "hello");
        assert_eq!(exit.code, Some(3));
    }

    #[test]
    fn output_held_at_the_high_water_mark_when_the_program_ends_still_all_arrives() {
        // A little more than the mark, with no line breaks for the terminal to change: the
        // reader is held at the mark, and the rest (a chunk in its hand and a few KiB in the
        // system's buffer) is small enough that the program can end before anything is taken.
        let n = HIGH_WATER + 8 * 1024;
        let (mut pty, wakes) = start(&format!("head -c {n} /dev/zero | tr '\\000' a"));
        let began = Instant::now();
        while pty.running() && began.elapsed() < Duration::from_secs(10) {
            let _ = wakes.recv_timeout(Duration::from_millis(100));
        }
        // On Linux the system holds the rest, so this is the case the test is for; elsewhere
        // the buffer may be smaller and the test then only checks that all of it arrives.
        if cfg!(target_os = "linux") {
            assert!(
                !pty.running(),
                "the program should end while the reader is held"
            );
        }
        if !pty.running() {
            // The old code called the output ended 50 ms after the end, held reader or not.
            let wait = Instant::now();
            while !pty.shared.lock().eof && wait.elapsed() < Duration::from_millis(300) {
                let _ = wakes.recv_timeout(Duration::from_millis(20));
            }
        }
        let (out, exit) = drain(&mut pty, &wakes);
        assert_eq!(out.len(), n, "output was lost after the program ended");
        assert!(out.iter().all(|&b| b == b'a'));
        assert!(exit.success());
    }

    #[test]
    fn a_background_child_that_keeps_writing_does_not_keep_the_end_from_being_told() {
        // `yes` goes on after `sh` has ended, holding the terminal and writing without pause.
        let (mut pty, wakes) = start("yes & sleep 0.3; exit 4");
        let (out, exit) = drain(&mut pty, &wakes);
        assert_eq!(exit.code, Some(4));
        assert!(out.starts_with(b"y\r\n"));
        // Dropping the terminal hangs `yes` up.
    }

    #[test]
    fn dropping_the_terminal_ends_a_program_that_ignores_hangup_once_it_reads() {
        // `cat` ignoring SIGHUP ends only when its terminal goes away, which needs every copy of
        // the master closed, the reading thread's too.
        let (pty, _wakes) = start("trap '' HUP; exec cat");
        let pid = pty.pid() as libc::pid_t;
        drop(pty);
        let began = Instant::now();
        // SAFETY: signal 0 only asks whether the process exists; the waiting thread reaps it.
        while unsafe { libc::kill(pid, 0) } == 0 {
            assert!(began.elapsed() < LIMIT, "the program outlived its terminal");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn a_killed_program_ends_by_the_signal_and_killing_twice_is_nothing() {
        let (mut pty, wakes) = start("exec sleep 30");
        pty.kill().unwrap();
        let (_, exit) = drain(&mut pty, &wakes);
        assert_eq!(exit.signal, Some(libc::SIGKILL));
        pty.kill().unwrap();
    }
}

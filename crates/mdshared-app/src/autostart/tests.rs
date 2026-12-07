//! Tests of `autostart`: the plans byte for byte for all three systems, the states, and the files
//! written and removed in a folder of the test's own. Nothing here touches the real registry,
//! `launchctl`, `HOME` or the autostart folders.

use super::*;

fn id() -> Identity {
    Identity::new("mdmix G6", "com.kaan88.mdmix").unwrap()
}

/// A folder of the test's own, empty, under the system's temporary folder.
fn scratch(what: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("mdshared-autostart-{what}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn an_identity_refuses_names_and_ids_no_entry_can_hold() {
    assert!(Identity::new("mdmix", "com.kaan88.mdmix").is_ok());
    assert!(Identity::new("Sözlük", "a_b-c.9").is_ok());
    let long_name = "x".repeat(MAX_NAME + 1);
    let long_id = "x".repeat(MAX_ID + 1);
    for (name, id) in [
        ("", "com.a"),
        ("   ", "com.a"),
        ("a\0b", "com.a"),
        ("a\nb", "com.a"),
        (long_name.as_str(), "com.a"),
        ("a", ""),
        ("a", ".hidden"),
        ("a", "-flag"),
        ("a", "com/a"),
        ("a", "com a"),
        ("a", "cöm.a"),
        ("a", "com.a\0"),
        ("a", long_id.as_str()),
    ] {
        assert!(
            matches!(Identity::new(name, id), Err(Error::Invalid(_))),
            "{name:?} {id:?}"
        );
    }
    let ok = Identity::new(&"x".repeat(MAX_NAME), &"x".repeat(MAX_ID)).unwrap();
    assert_eq!((ok.name().len(), ok.id().len()), (MAX_NAME, MAX_ID));
}

#[test]
fn a_command_keeps_its_program_and_arguments_in_order() {
    let c = Command::new("/a/b").arg("--tray").args(["x", "y"]);
    assert_eq!(c.program(), Path::new("/a/b"));
    assert_eq!(c.arguments(), ["--tray", "x", "y"].map(OsString::from));
}

#[test]
fn the_windows_run_value_is_the_quoted_program_and_its_arguments() {
    let c = Command::new(r"C:\Program Files\mdmix\g6-gui.exe").args(["--tray", "a b", ""]);
    assert_eq!(
        plan(&Target::RunValue, &id(), Some(&c)).unwrap(),
        Plan::RunValue {
            name: "mdmix G6".into(),
            data: Some(r#""C:\Program Files\mdmix\g6-gui.exe" --tray "a b" """#.into()),
        }
    );
    assert_eq!(
        plan(&Target::RunValue, &id(), None).unwrap(),
        Plan::RunValue {
            name: "mdmix G6".into(),
            data: None,
        }
    );
}

#[test]
fn the_launch_agent_is_this_exact_plist() {
    let dir = PathBuf::from("/Users/u/Library/LaunchAgents");
    let target = Target::LaunchAgents(dir.clone());
    let c = Command::new("/Applications/mdmix & G6.app/Contents/MacOS/mdmix").arg("--tray");
    let want = "\
<?xml version=\"1.0\" encoding=\"UTF-8\"?>
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">
<plist version=\"1.0\">
<dict>
\t<key>Label</key>
\t<string>com.kaan88.mdmix</string>
\t<key>ProgramArguments</key>
\t<array>
\t\t<string>/Applications/mdmix &amp; G6.app/Contents/MacOS/mdmix</string>
\t\t<string>--tray</string>
\t</array>
\t<key>RunAtLoad</key>
\t<true/>
\t<key>ProcessType</key>
\t<string>Interactive</string>
</dict>
</plist>
";
    assert_eq!(
        plan(&target, &id(), Some(&c)).unwrap(),
        Plan::File {
            path: dir.join("com.kaan88.mdmix.plist"),
            contents: Some(want.into()),
        }
    );
    let odd = Command::new("/x").arg(r#"<a> "b" 'c'"#);
    let Plan::File {
        contents: Some(text),
        ..
    } = plan(&target, &id(), Some(&odd)).unwrap()
    else {
        panic!("a file plan");
    };
    assert!(text.contains("<string>&lt;a&gt; &quot;b&quot; &apos;c&apos;</string>"));
    assert_eq!(
        plan(&target, &id(), None).unwrap(),
        Plan::File {
            path: dir.join("com.kaan88.mdmix.plist"),
            contents: None,
        }
    );
}

#[test]
fn the_desktop_entry_is_this_exact_file() {
    let dir = PathBuf::from("/home/u/.config/autostart");
    let target = Target::XdgAutostart(dir.clone());
    let c = Command::new("/opt/My Apps/mdmix.AppImage").args(["--tray", "50%", r"a\b", "$x"]);
    let want = "[Desktop Entry]\nType=Application\nName=mdmix G6\nExec=\"/opt/My Apps/mdmix.AppImage\" --tray 50%% \"a\\\\\\\\b\" \"\\\\$x\"\nX-GNOME-Autostart-enabled=true\n";
    assert_eq!(
        plan(&target, &id(), Some(&c)).unwrap(),
        Plan::File {
            path: dir.join("com.kaan88.mdmix.desktop"),
            contents: Some(want.into()),
        }
    );
    let slashed = Identity::new(r"a\b", "a").unwrap();
    let Plan::File {
        contents: Some(text),
        ..
    } = plan(&target, &slashed, Some(&Command::new("/x"))).unwrap()
    else {
        panic!("a file plan");
    };
    assert!(text.contains("\nName=a\\\\b\n"), "{text}");
}

#[test]
fn a_command_no_entry_can_hold_is_refused_for_every_target() {
    let targets = [
        Target::RunValue,
        Target::LaunchAgents("/l".into()),
        Target::XdgAutostart("/x".into()),
    ];
    let (win, unix) = (r"C:\x.exe", "/x");
    for target in &targets {
        let program = if *target == Target::RunValue {
            win
        } else {
            unix
        };
        for bad in [
            Command::new("relative/x"),
            Command::new(""),
            Command::new(program).arg("a\nb"),
            Command::new(program).arg("a\0b"),
            Command::new(format!("{program}\0")),
        ] {
            assert!(
                matches!(plan(target, &id(), Some(&bad)), Err(Error::Invalid(_))),
                "{target:?} {bad:?}"
            );
        }
    }
    assert!(matches!(
        plan(&Target::RunValue, &id(), Some(&Command::new("/usr/bin/x"))),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        plan(
            &Target::RunValue,
            &id(),
            Some(&Command::new(r#"C:\a"b.exe"#))
        ),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        plan(&targets[1], &id(), Some(&Command::new(r"C:\x.exe"))),
        Err(Error::Invalid(_))
    ));
}

#[cfg(unix)]
#[test]
fn a_path_that_is_not_unicode_is_refused_not_mangled() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let bad = OsStr::from_bytes(b"/opt/\xff/x");
    let target = Target::XdgAutostart("/x".into());
    assert!(matches!(
        plan(&target, &id(), Some(&Command::new(bad))),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        plan(&target, &id(), Some(&Command::new("/x").arg(bad))),
        Err(Error::Invalid(_))
    ));
}

#[test]
fn a_run_value_is_ours_when_it_starts_this_program_whatever_the_case_and_slashes() {
    let t = Target::RunValue;
    let exe = Path::new(r"C:\Apps\g6-gui.exe");
    assert_eq!(classify(&t, None, false, exe), State::Off);
    assert_eq!(classify(&t, None, true, exe), State::Off);
    let ours = r#""c:/apps/G6-GUI.exe" --tray"#;
    assert_eq!(classify(&t, Some(ours), false, exe), State::Ours);
    assert_eq!(classify(&t, Some(ours), true, exe), State::Disabled);
    let other = r#""D:\old\g6-gui.exe" --tray"#;
    assert_eq!(
        classify(&t, Some(other), false, exe),
        State::Other(r"D:\old\g6-gui.exe".into())
    );
    assert_eq!(
        classify(&t, Some(other), true, exe),
        State::Other(r"D:\old\g6-gui.exe".into())
    );
    assert_eq!(
        classify(&t, Some(""), false, exe),
        State::Other(String::new())
    );
    assert!(classify(&t, Some(ours), false, exe).is_on());
    assert!(!classify(&t, Some(ours), true, exe).is_on());
}

#[test]
fn a_plan_classifies_as_ours_for_its_own_program_on_every_target() {
    let cases = [
        (Target::RunValue, r"C:\A B\x.exe"),
        (
            Target::LaunchAgents("/l".into()),
            "/Applications/A & B.app/Contents/MacOS/x",
        ),
        (
            Target::XdgAutostart("/x".into()),
            "/opt/a \"b\" $c%/x.AppImage",
        ),
    ];
    for (target, program) in cases {
        let c = Command::new(program).arg("--tray");
        let text = match plan(&target, &id(), Some(&c)).unwrap() {
            Plan::RunValue { data, .. } => data.unwrap(),
            Plan::File { contents, .. } => contents.unwrap(),
        };
        let exe = Path::new(program);
        assert_eq!(
            classify(&target, Some(&text), false, exe),
            State::Ours,
            "{target:?}"
        );
        assert_eq!(classify(&target, Some(&text), true, exe), State::Disabled);
        assert_eq!(
            classify(&target, Some(&text), false, Path::new("/elsewhere")),
            State::Other(program.into())
        );
    }
}

#[test]
fn a_desktop_entry_hidden_or_turned_off_by_gnome_is_disabled() {
    let t = Target::XdgAutostart("/x".into());
    let exe = Path::new("/opt/x");
    for text in [
        "[Desktop Entry]\nExec=/opt/x\nHidden=true\n",
        "[Desktop Entry]\nExec=/opt/x --tray\nX-GNOME-Autostart-enabled=false\n",
    ] {
        assert_eq!(classify(&t, Some(text), false, exe), State::Disabled);
    }
    assert_eq!(
        classify(&t, Some("[Desktop Entry]\nExec=/opt/x\n"), false, exe),
        State::Ours
    );
    assert_eq!(
        classify(&t, Some("[Desktop Entry]\nHidden=true\n"), false, exe),
        State::Other(String::new())
    );
}

#[test]
fn the_place_comes_from_absolute_variables_only() {
    let env = |pairs: &'static [(&'static str, &'static str)]| {
        move |name: &str| {
            pairs
                .iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| OsString::from(v))
        }
    };
    let full = env(&[("HOME", "/home/u"), ("XDG_CONFIG_HOME", "/cfg")]);
    let home_only = env(&[("HOME", "/home/u"), ("XDG_CONFIG_HOME", "relative")]);
    let relative = env(&[("HOME", "home/u")]);
    let nothing = env(&[]);
    if cfg!(windows) {
        for var in [full, home_only, relative, nothing] {
            assert_eq!(Target::from_env(var), Some(Target::RunValue));
        }
    } else if cfg!(target_os = "macos") {
        assert_eq!(
            Target::from_env(full),
            Some(Target::LaunchAgents("/home/u/Library/LaunchAgents".into()))
        );
        assert_eq!(Target::from_env(relative), None);
        assert_eq!(Target::from_env(nothing), None);
    } else {
        assert_eq!(
            Target::from_env(full),
            Some(Target::XdgAutostart("/cfg/autostart".into()))
        );
        assert_eq!(
            Target::from_env(home_only),
            Some(Target::XdgAutostart("/home/u/.config/autostart".into()))
        );
        assert_eq!(Target::from_env(relative), None);
        assert_eq!(Target::from_env(nothing), None);
    }
}

#[test]
fn a_file_entry_is_written_read_classified_and_removed_in_a_folder_of_the_tests_own() {
    let root = scratch("files");
    for target in [
        Target::LaunchAgents(root.join("LaunchAgents")),
        Target::XdgAutostart(root.join("config/autostart")),
    ] {
        let exe = Path::new("/opt/x");
        assert_eq!(read(&target, &id()), None);
        let on = plan(&target, &id(), Some(&Command::new(exe).arg("--tray"))).unwrap();
        apply(&on).unwrap();
        let text = read(&target, &id()).unwrap();
        let Plan::File { path, contents } = &on else {
            panic!("a file plan");
        };
        assert_eq!(Some(&text), contents.as_ref());
        assert_eq!(std::fs::read_to_string(path).unwrap(), text);
        assert_eq!(classify(&target, Some(&text), false, exe), State::Ours);
        // Written again whole, with no file left beside it.
        apply(&on).unwrap();
        let names: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, [path.file_name().unwrap().to_owned()]);
        let off = plan(&target, &id(), None).unwrap();
        apply(&off).unwrap();
        assert_eq!(read(&target, &id()), None);
        apply(&off).unwrap();
    }
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn an_entry_that_cannot_be_read_as_text_is_another_programs() {
    let root = scratch("unreadable");
    let target = Target::XdgAutostart(root.clone());
    let path = target.file(&id()).unwrap();
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(&path, b"\xff\xfe not text").unwrap();
    assert_eq!(read(&target, &id()).as_deref(), Some(""));
    assert_eq!(
        classify(&target, Some(""), false, Path::new("/x")),
        State::Other(String::new())
    );
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    assert_eq!(read(&target, &id()).as_deref(), Some(""));
    assert!(matches!(
        apply(&plan(&target, &id(), None).unwrap()),
        Err(Error::Io(_))
    ));
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_file_plan_with_no_folder_is_an_error_not_a_panic() {
    for path in ["", "name-only"] {
        let plan = Plan::File {
            path: path.into(),
            contents: Some("x".into()),
        };
        assert!(matches!(apply(&plan), Err(Error::Io(_))), "{path:?}");
    }
}

#[cfg(not(windows))]
#[test]
fn a_run_value_is_neither_read_nor_written_off_windows() {
    assert_eq!(read(&Target::RunValue, &id()), None);
    let plan = plan(&Target::RunValue, &id(), Some(&Command::new(r"C:\x.exe"))).unwrap();
    assert!(matches!(apply(&plan), Err(Error::Unsupported)));
}

#[test]
fn every_error_says_something() {
    let errors = [
        Error::Invalid("why"),
        Error::NotInBundle,
        Error::Bundle(Blocker::Translocated),
        Error::NoPlace,
        Error::Unsupported,
        Error::Io(io::Error::from(io::ErrorKind::PermissionDenied)),
        Error::System("no".into()),
    ];
    for e in errors {
        assert!(!e.to_string().is_empty());
    }
}

#[test]
fn the_launcher_is_this_program_outside_an_appimage() {
    if std::env::var_os("APPIMAGE").is_none() {
        assert_eq!(launcher(), std::env::current_exe().ok());
    }
}

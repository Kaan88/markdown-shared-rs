# How a Windows batch file is started, second guard (`mdshared-pty`, review C1 to C6)

A read-only security review (2026-12-02, of `752c30a`) of the Windows launcher
(`crates/mdshared-pty/src/windows.rs`) found six ways the `.cmd` / `.bat` path could run
another file or another interpreter than the caller meant, or change an argument. The first
guard is PR #171 (review OH1, `t2-pty.md`): a batch name with trailing spaces or dots skipped
`cmd.exe`'s quoting. Each finding below was checked on Windows 11 before the fix, with a
test that failed then and passes now, or by hand where a test cannot show it.

## What changed

- **C1, the file's own path was not checked (major, confirmed).** The arguments of a batch
  file were refused for a `"`, a `%` or a line break, but its path was not. `cmd.exe`
  expands `%NAME%` inside quotes too, so a folder named `%MDS_PTY_EXPAND%`, which passed the
  check that the file exists, became `elsewhere` once the program's environment had
  `MDS_PTY_EXPAND=elsewhere`, and `...\elsewhere\run.cmd` ran: measured before the fix. Now the
  file's full path gets the same check as the arguments (`"`, `%`, CR, LF, NUL) and is refused
  with `InvalidInput`, also when the file was found on the `PATH`. A `!` is accepted, since
  `/v:off` (C4) keeps it literal. Test:
  `a_batch_file_whose_path_cmd_would_expand_is_refused`.
- **C2, a relative path was read from two folders (major, confirmed).** A relative `PATH`
  entry (or a relative name with a relative `cwd`) was looked up in the caller's working
  folder, and the relative result was handed to `cmd.exe`, which read it from the program's
  working folder (`Command::cwd`). With a file of the same name there, that file ran:
  measured before the fix. `resolve` now gives the full path (`std::path::absolute`, against
  the caller's folder, where the file was found), and that exact path is what `cmd.exe` is
  given and what `CreateProcessW` starts. Test:
  `a_batch_file_found_through_a_relative_path_entry_runs_by_its_full_path`.
- **C3, the interpreter came from the program's environment (major, confirmed).** It was the
  program's `COMSPEC` when that named a file, else a `cmd.exe` found on the program's `PATH`.
  An application that lets a project set the program's environment would let it choose the
  interpreter of a batch file the application trusts; before the fix `COMSPEC=hostname.exe`
  ran `hostname.exe`. It is now `cmd.exe` in the system folder (`GetSystemDirectoryW`, the
  new `Win32_System_SystemInformation` feature of `windows-sys`, which is already in the
  lock). Neither `COMSPEC` nor the `PATH` is read for it. Test:
  `a_batch_file_runs_through_the_systems_cmd_whatever_the_environment_names` (both through
  `COMSPEC` and through a `cmd.exe` on the `PATH`).
- **C4, delayed expansion (minor, confirmed in its mechanism).** `cmd.exe` was started without
  `/v:off`, so where the registry turns delayed expansion on
  (`HKCU` or `HKLM\Software\Microsoft\Command Processor\DelayedExpansion`), `!USERNAME!` in an
  argument came to the file changed, though `Command::arg` says it is passed as it is.
  Measured by hand with `/v:on`, which is what that registry value does: the argument came
  back as the user's name; with `/v:on /v:off` it came back as typed. The registry was not
  changed for the test. The line is now `cmd.exe /d /v:off /s /c ...`; `/d` (skip the
  registry's `AutoRun` commands, which would run before the file) was there already. Test:
  `a_batch_files_shell_skips_autorun_and_keeps_delayed_expansion_off` checks the line, and
  that a folder named `bang!<id>!` and an argument `!MDS_PTY_BANG!` reach the file as they are.
  It fails before the fix on the line; the run itself cannot fail on a machine with the
  registry value unset, as it is here.
- **C5, trailing dots under `\\?\` (minor, confirmed in the code, not reachable in practice).**
  The trailing spaces and dots were taken off a `\\?\` name too, where they are part of the
  name: `\\?\...\v.cmd.` (a file of its own) was found, and `\\?\...\v.cmd`, its sibling, was
  what `cmd.exe` would be given. `cmd.exe` on Windows 11 does not run a `\\?\` path at all
  ("The system cannot find the path specified"), so no other file ran. Such a batch name is
  now refused with `InvalidInput`. Other `\\?\` batch paths are started as before (and fail in
  `cmd.exe` as before). Test: `a_verbatim_batch_name_with_trailing_spaces_or_dots_is_refused`.
- **C6, suffixes after an extension (minor, confirmed).** `.exe`, `.com`, `.cmd`, `.bat` were
  tried after every name, so an absent `tool.exe` was found as `tool.exe.cmd`, a batch file
  where a program was named. A name with an extension is now tried as it is, then with `.exe`
  and `.com` added (so a versioned `python3.12` still finds `python3.12.exe`), and never with
  `.cmd` or `.bat` added; a name without one keeps the full list. Test:
  `a_name_with_an_extension_is_never_tried_as_a_batch_file_but_may_be_an_exe`.

## Checked and left alone

- **An alternate data stream** (`t.bat::$DATA`, `T.BAT::$Data`): its extension is not `.bat`
  to this crate, so it would take the C runtime's quoting, but Windows does not start such a
  name as a batch file: `CreateProcessW` fails with error 193 ("not a valid Win32
  application"), and nothing runs. Not a hole; the test
  `a_batch_file_named_by_its_data_stream_is_not_started_by_the_system` keeps it so.
- **A name whose extension only starts with `bat`** (`u.batx`): also error 193, nothing runs.
- **8.3 short names:** a short name keeps the first three letters of the extension
  (`longername.cmd` is `LONGER~1.CMD` here), so it is read as a batch file and gets the
  guard: measured, `x&echo INJ_ECTED` came through quoted. A long name such as `t.batx`
  (short name `T475A~1.BAT` here) is not a batch file by its long name and is not started
  (above); by its short name it is read as a batch file and gets the guard (`cmd.exe` then ran
  nothing and printed nothing, measured). No spelling was found that this crate reads as
  another kind of file while Windows starts it as a batch file.
- **The extension's case:** compared without regard to case (`T.BAT`, `Probe.CMD` run through
  the shell with the guard), measured and tested.

## What a caller may notice

- A name with an extension (`tool.exe`, `python3.12`) no longer finds a `.cmd` or `.bat`
  named after it (`tool.exe.cmd`); it still finds `python3.12.exe` and `cl.v2.com`.
- A batch file under a folder with a `%` in its name, or named by a `\\?\` path ending in
  spaces or dots, is refused at `Pty::spawn` rather than run.
- `COMSPEC` no longer chooses the interpreter of a batch file.
- A batch file whose author relied on delayed expansion being on by the registry now starts
  with it off; `setlocal EnableDelayedExpansion` in the file turns it on.
- No signature changed; the refusals are `io::ErrorKind::InvalidInput`, as before.

## Run and not run

Run on Windows 11 (build 26300): `cargo test -p mdshared-pty` and its `--release` form (26
tests and the doctest; the six new finding tests failed before the fix, five of them by
running the wrong file or program or by spawning what is now refused, and pass after),
`cargo clippy -p mdshared-pty --all-targets -- -D warnings` and its `--release` form,
`cargo fmt --all --check`, `bash .github/scripts/check-unsafe.sh`,
`bash .github/scripts/check-catalogue.sh`. One full run had
`the_program_sees_the_size_and_a_new_one` time out after the resize to one cell (the key for
`pause` did not end it); it passed alone three times out of four and in the next two full
runs. That test starts `cmd.exe` itself, whose command line this change does not alter, so it
is an older intermittent failure, not this change.

Not run: the Unix side is not touched (the change is under `cfg(windows)`); the crate was
type-checked with clippy for `x86_64-unknown-linux-gnu`, not run there. Windows 10 and
the registry's delayed-expansion setting were not tried; `cmd.exe`'s refusal of `\\?\` paths
was seen on Windows 11 only. The other workspace checks of `AGENTS.md` were not run, since no
other crate changed. Nothing here is seen by a person; there is nothing to look at.

Still open: the file is checked and then opened by `cmd.exe` by name, so a folder another
user can write to may swap it in between (true of any start by name). `%` in a user's folder
names now refuses batch files under them; no form of quoting passes a `%` to `cmd.exe`.

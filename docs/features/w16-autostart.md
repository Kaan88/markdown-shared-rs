# Start the application when the user signs in (`autostart`, roadmap W16)

mdmix (a sound card's control panel that lives in the tray) has a "Start with Windows" switch
that writes the Run value itself. Its port to macOS and then Linux needs the same switch there,
and mdmail has its own copy of all three systems' code. `mdshared_app::autostart` is that code
once, for any application, built from the behaviour of mdmail's `platform/{win,macos,mod}.rs`
and mdmix's `g6-osaudio/src/desktop.rs` (not copied: their application-specific parts, a
profile argument and a fixed name, stay there). It is a new module; nothing that existed
changed.

## The API

```rust
pub struct Identity;                       // Identity::new(name, id) -> Result<Identity, Error>; name(), id()
pub struct Command;                        // Command::new(program).arg(a).args(..); program(), arguments()
#[non_exhaustive] pub enum State { Off, Ours, Other(String), Disabled }   // State::is_on()
#[non_exhaustive] pub enum Target { RunValue, LaunchAgents(PathBuf), XdgAutostart(PathBuf) }
    // Target::here(), Target::from_env(var), Target::file(&id)
#[non_exhaustive] pub enum Plan { RunValue { name, data: Option<String> }, File { path, contents: Option<String> } }
#[non_exhaustive] pub enum Error { Invalid(&'static str), NotInBundle, Bundle(Blocker), NoPlace, Unsupported, Io(io::Error), System(String) }

pub fn launcher() -> Option<PathBuf>;
pub fn plan(target: &Target, id: &Identity, command: Option<&Command>) -> Result<Plan, Error>;
pub fn classify(target: &Target, entry: Option<&str>, turned_off: bool, exe: &Path) -> State;
pub fn read(target: &Target, id: &Identity) -> Option<String>;
pub fn apply(plan: &Plan) -> Result<(), Error>;
pub fn state(id: &Identity, exe: &Path) -> State;
pub fn set(id: &Identity, command: Option<&Command>) -> Result<(), Error>;
pub const RUN_KEY, STARTUP_APPROVED_KEY: &str; pub const LAUNCHCTL_TIMEOUT: Duration; pub const MAX_ID, MAX_NAME: usize;
```

An application keeps an `Identity` (`"mdmix"`, `"com.kaan88.mdmix"`), shows its switch as
`state(&id, &launcher) == State::Ours`, and calls `set` when the user flips it.

## Decisions

- **Pure plans, apart from the system.** `plan` and `classify` are pure and the same on every
  host, so the tests check a Windows Run value, a plist and a desktop entry byte for byte on
  any system. `read` and `apply` touch only the entry (a file, or the Run value), so a test
  points them at a folder of its own. `state` and `set` are the only functions that find the
  real place (`Target::here`) and talk to the rest of the system.
- **`set` is the user's own switch; `apply` is not.** Turning on with `set` takes back a "turned
  off" the user left elsewhere: the `StartupApproved\Run` value is removed on Windows,
  `launchctl enable gui/<uid>/<id>` runs on macOS, and the Linux file is written whole (so
  `Hidden=true` goes). The user's switch is the newer word, as mdmail decided. An application
  that rewrites its entry for another reason (the program moved) uses `apply(&plan(..))`,
  which writes the entry and leaves that choice alone.
- **Four states.** `Off` (no entry), `Ours`, `Other(program)` (the entry starts another copy:
  an older one, moved or deleted; shown as off, replaced when turned on), `Disabled` (this
  program's entry, turned off in Task Manager, Login Items, or by `Hidden` /
  `X-GNOME-Autostart-enabled=false`). Only the program is compared, not the arguments, so an
  entry written by an older version with other arguments is still ours. Windows compares
  without regard to case and slash direction (mdmix's rule); macOS and Linux compare paths as
  they are. An entry that cannot be read as text, or names no program, is `Other("")`.
- **macOS refuses a copy that will be gone.** `set(.., Some(..))` refuses a program that is not
  `X.app/Contents/MacOS/<exe>` (`Error::NotInBundle`), and one whose bundle is translocated or
  on a read-only volume (`Error::Bundle`, from `bundle::blocker`), before anything is written.
  A folder that cannot be written is not a reason here. `launchctl bootstrap` is never called:
  the plist takes effect at the next sign-in and no second copy starts now. Each `launchctl`
  call is stopped after `LAUNCHCTL_TIMEOUT` (3 s); `print-disabled` that does not answer reads
  as "not turned off".
- **Quoting by each system's rules.** Windows: the program in double quotes (a path with `"` is
  refused), each argument as `CommandLineToArgvW` reads it (tested against a second, plain
  parser of those rules). Linux: the Desktop Entry specification's `Exec` rules, quoting
  first, then the string rule's doubled backslashes (so a literal `\` in a quoted argument is
  four), `%` as `%%`; tested by reading each word back. macOS: XML with `&`, `<`, `>`, `"` and
  `'` escaped, written here, no plist crate.
- **Nonsense in.** An empty or control-character name, an id outside `[A-Za-z0-9._-]` (or
  starting with `.` or `-`, or over 200 bytes), a relative program, a program or argument that
  is not valid Unicode or holds a control character: `Error::Invalid`, never a panic or a
  mangled entry.
- **Files written whole.** A hidden file beside the entry, renamed over it.
- **The AppImage.** `launcher()` gives `$APPIMAGE` (through `appimage::path`) on Linux when it
  names an existing file, since the mount point `current_exe` gives changes every run.
- **`unsafe`.** `autostart/windows.rs` (the registry through `windows-sys`, already a
  dependency with `Win32_System_Registry`) and a new crate-private `user_id.rs` (`geteuid` for
  the `gui/<uid>` domain). Both are in
  `.github/unsafe-allowed.txt`.

## Deliberately not here

Starting the application now; `SMAppService` (needs a signed helper); the machine-wide places;
a delay, a condition or `KeepAlive`; Flatpak and Snap (they have a portal for this); the words
of the switch and the errors in the application's language.

## What was run

On a Mac (Apple Silicon, macOS, Rust 1.100.1): the module's 30 tests and the crate's whole
test suite, the ten commands of AGENTS.md, `check-catalogue.sh` and `check-unsafe.sh`. The
tests write files only in a folder of their own under the temporary folder; none touches the
real `HOME`, registry or `launchctl` (the time-limit test runs `/bin/sleep` and `/bin/echo`).

Compiled, not run: Linux (`cargo clippy -p mdshared-app --all-targets --target
x86_64-unknown-linux-gnu`, a stub `pkg-config`) and Windows (`--target x86_64-pc-windows-msvc`,
clippy, with the registry test in a key of its own, `HKCU\Software\mdshared-test-autostart-*`).

Not tried by anyone: a real sign-in on any system; `launchctl enable` and `print-disabled`
against a real Login Items switch; Task Manager's Startup apps; a GNOME or KDE session
reading the desktop entry. Not seen by a person.

//! Start the application when the user signs in, on Windows, macOS and Linux, through one API.
//!
//! Each system keeps the list of what starts at sign-in in a place of its own:
//!
//! | System | The entry | Turned off by the user without removing it |
//! |---|---|---|
//! | Windows | the string value `<name>` of `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`: the program, quoted, and its arguments | Task Manager's Startup apps: a binary value `<name>` under `...\Explorer\StartupApproved\Run` whose first byte is odd |
//! | macOS | a LaunchAgent, `~/Library/LaunchAgents/<id>.plist`: `Label`, `ProgramArguments`, `RunAtLoad`, `ProcessType` `Interactive` | System Settings > General > Login Items: `launchctl print-disabled gui/<uid>` lists `"<id>" => disabled` (or `=> true`) |
//! | Linux | an XDG autostart entry, `$XDG_CONFIG_HOME/autostart/<id>.desktop` (or `~/.config/autostart`) | `Hidden=true` or `X-GNOME-Autostart-enabled=false` in the entry |
//!
//! The module is in two layers. The pure one is the same on every system and is what the tests
//! check, byte for byte: [`plan`] gives what turning the entry on or off writes (the Run value's
//! data, or a file's path and contents) for a [`Target`], and [`classify`] says what an entry that
//! is there means for this program ([`State`]). [`read`] and [`apply`] read and write a plan's
//! entry and nothing else, so a test can point them at a folder of its own. The system layer,
//! [`state`] and [`set`], works on the real place ([`Target::here`]) and does what a user's own
//! switch should: [`set`] also clears a "turned off" the user left in Task Manager or Login Items,
//! and on macOS refuses an application that is not in a `.app` bundle that will still be there at
//! the next sign-in.
//!
//! What the caller owns: the [`Identity`] (the name the user sees, and a reverse-DNS id for the
//! file names), the [`Command`] (usually [`launcher`] and an argument such as `--tray` that tells
//! a start at sign-in from one by the user), the switch in its settings, and when to call [`set`].
//! Nothing here runs at sign-in; the system starts the command.
//!
//! ```no_run
//! use mdshared_app::autostart::{self, Command, Identity, State};
//! let id = Identity::new("mdmix", "com.kaan88.mdmix").unwrap();
//! let exe = autostart::launcher().unwrap();
//! let on = autostart::state(&id, &exe) == State::Ours;
//! // The user flipped the switch:
//! autostart::set(&id, (!on).then(|| Command::new(&exe).arg("--tray")).as_ref()).unwrap();
//! ```
//!
//! # Ours, another copy's, turned off
//!
//! An entry of the application's name or id may start a different copy (an older one, moved, or
//! deleted): [`State::Other`], with the program it starts. A switch shows it as off (this copy
//! does not start), and turning it on replaces that entry. An entry of this program that the
//! system will not run is [`State::Disabled`]. Only the program is compared, not the arguments:
//! an entry written by an older version with other arguments is still [`State::Ours`]. Windows
//! compares without regard to case or slash direction; macOS and Linux compare the paths as they
//! are.
//!
//! # macOS
//!
//! The plist takes effect at the next sign-in: nothing here calls `launchctl bootstrap`, so
//! turning the switch on does not start a second copy now. Turning it on (with [`set`]) refuses,
//! with [`Error::NotInBundle`], a program that is not `X.app/Contents/MacOS/<exe>` (a cargo build),
//! and with [`Error::Bundle`] one that runs translocated or from a read-only volume (an
//! application opened from its disk image or from Downloads before it was moved): that copy is
//! gone at the next sign-in. It then runs `launchctl enable gui/<uid>/<id>`, which takes back a
//! "turned off" in Login Items. Every `launchctl` call has a time limit of [`LAUNCHCTL_TIMEOUT`].
//!
//! # Deliberately not here
//!
//! - Starting the application now, or registering with `SMAppService` (macOS 13's Login Items
//!   API needs a signed helper bundle; a LaunchAgent plist works on every version).
//! - The machine-wide places (`HKLM`, `/Library/LaunchAgents`, `/etc/xdg/autostart`): this is per
//!   user, and needs no administrator.
//! - A delay, a condition or a restart after a crash (`KeepAlive`, `X-GNOME-Autostart-Delay`).
//! - Flatpak and Snap, whose sandbox has a portal (`org.freedesktop.portal.Background`) for this.
//! - The words of the switch and of the errors in the application's language: [`Error`]'s text
//!   is plain English, and an application words its own from the variant.
//!
//! Verified: the tests (`autostart/tests.rs`), the plans byte for byte for all three systems on
//! every host, and files written, read, classified and removed in a folder of the test's own.
//! Not verified by a test: the real registry, `launchctl` and a sign-in on any system (the tests
//! touch none of them); see the feature note `docs/features/w16-autostart.md` for what was run.

use std::ffi::OsString;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::bundle::Blocker;

#[cfg(target_os = "macos")]
mod macos;
mod text;
#[cfg(windows)]
mod windows;

/// The key under `HKEY_CURRENT_USER` whose values Windows starts at sign-in.
pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// The key under `HKEY_CURRENT_USER` where Task Manager's Startup apps records that the user
/// turned a Run value off.
pub const STARTUP_APPROVED_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

/// How long a `launchctl` call may take before it is stopped and taken as no answer.
pub const LAUNCHCTL_TIMEOUT: Duration = Duration::from_secs(3);

/// The longest id [`Identity::new`] takes, in bytes. A file name is at most 255 bytes, and the id
/// gets `.desktop` or `.plist` after it.
pub const MAX_ID: usize = 200;

/// The longest name [`Identity::new`] takes, in characters.
pub const MAX_NAME: usize = 200;

/// Who the entry belongs to. Built by [`Identity::new`], which checks both parts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    name: String,
    id: String,
}

impl Identity {
    /// An identity of `name`, the application's name as the user sees it (the Windows Run value's
    /// name, the `Name=` of the Linux entry), and `id`, a reverse-DNS label such as
    /// `com.kaan88.mdmix` (the macOS `Label` and file name, the Linux file name).
    ///
    /// [`Error::Invalid`] for a name that is empty or only spaces, longer than [`MAX_NAME`]
    /// characters or holds a control character (a NUL or a line break would cut a file's line
    /// or a registry string); and for an id that is empty, longer than [`MAX_ID`] bytes, starts
    /// with a dot or a hyphen, or holds anything but ASCII letters, digits, `.`, `-` and `_`.
    pub fn new(name: &str, id: &str) -> Result<Identity, Error> {
        if name.trim().is_empty() {
            return Err(Error::Invalid("the name is empty"));
        }
        if name.chars().count() > MAX_NAME {
            return Err(Error::Invalid("the name is too long"));
        }
        if name.chars().any(char::is_control) {
            return Err(Error::Invalid("the name holds a control character"));
        }
        if id.is_empty() || id.len() > MAX_ID {
            return Err(Error::Invalid("the id is empty or too long"));
        }
        if id.starts_with(['.', '-'])
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
        {
            return Err(Error::Invalid(
                "the id holds characters other than letters, digits, '.', '-' and '_'",
            ));
        }
        Ok(Identity {
            name: name.to_owned(),
            id: id.to_owned(),
        })
    }

    /// The name the user sees.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The reverse-DNS id.
    pub fn id(&self) -> &str {
        &self.id
    }
}

/// What the system starts: a program and its arguments. Checked when it is planned ([`plan`]):
/// the program must be an absolute path, and the program and every argument valid Unicode with
/// no control character.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    program: PathBuf,
    args: Vec<OsString>,
}

impl Command {
    /// The program `program`, with no arguments yet.
    pub fn new(program: impl Into<PathBuf>) -> Command {
        Command {
            program: program.into(),
            args: Vec::new(),
        }
    }

    /// The command with `arg` added after the others.
    pub fn arg(mut self, arg: impl Into<OsString>) -> Command {
        self.args.push(arg.into());
        self
    }

    /// The command with each of `args` added after the others, in order.
    pub fn args<I, A>(mut self, args: I) -> Command
    where
        I: IntoIterator<Item = A>,
        A: Into<OsString>,
    {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }

    /// The program.
    pub fn program(&self) -> &Path {
        &self.program
    }

    /// The arguments, in order.
    pub fn arguments(&self) -> &[OsString] {
        &self.args
    }
}

/// What the entry of an [`Identity`] is, seen from one program.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum State {
    /// There is no entry.
    Off,
    /// The entry starts this program, and the system will run it.
    Ours,
    /// The entry starts another program: its path as the entry writes it. Empty when the entry
    /// names no program that can be read (a damaged or unreadable file). Whether the system would
    /// run it is not looked at.
    Other(String),
    /// The entry starts this program, and the user turned it off without removing it (Task
    /// Manager's Startup apps, Login Items, `Hidden=true`): the system will not run it.
    Disabled,
}

impl State {
    /// Whether this program starts at the next sign-in: only [`State::Ours`].
    pub fn is_on(&self) -> bool {
        *self == State::Ours
    }
}

/// Where the entries are: one of the three systems' places. [`Target::here`] gives this system's
/// real one; a test names a folder of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Target {
    /// Windows: the values of [`RUN_KEY`] under `HKEY_CURRENT_USER`.
    RunValue,
    /// macOS: this folder of LaunchAgent plists, `~/Library/LaunchAgents`.
    LaunchAgents(PathBuf),
    /// Linux and other Unix desktops: this XDG autostart folder, `$XDG_CONFIG_HOME/autostart`.
    XdgAutostart(PathBuf),
}

impl Target {
    /// This system's place for this user, from the environment. `None` when the folder cannot
    /// be told (no `HOME`, or one that is not an absolute path).
    pub fn here() -> Option<Target> {
        Target::from_env(|name| std::env::var_os(name))
    }

    /// [`Target::here`], with the variables `var` gives. Only absolute paths are taken:
    /// a relative `XDG_CONFIG_HOME` is ignored (the XDG specification says so), and a relative
    /// `HOME` gives `None`.
    pub fn from_env(var: impl Fn(&str) -> Option<OsString>) -> Option<Target> {
        let env = |name: &str| var(name).map(PathBuf::from).filter(|p| p.is_absolute());
        if cfg!(windows) {
            Some(Target::RunValue)
        } else if cfg!(target_os = "macos") {
            env("HOME").map(|h| Target::LaunchAgents(h.join("Library/LaunchAgents")))
        } else {
            env("XDG_CONFIG_HOME")
                .or_else(|| env("HOME").map(|h| h.join(".config")))
                .map(|c| Target::XdgAutostart(c.join("autostart")))
        }
    }

    /// The file of `id`'s entry in this place; `None` for [`Target::RunValue`], which has none.
    pub fn file(&self, id: &Identity) -> Option<PathBuf> {
        match self {
            Target::RunValue => None,
            Target::LaunchAgents(dir) => Some(dir.join(format!("{}.plist", id.id))),
            Target::XdgAutostart(dir) => Some(dir.join(format!("{}.desktop", id.id))),
        }
    }
}

/// What turning an entry on or off writes, built by [`plan`] and written by [`apply`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Plan {
    /// The Run value `name`: written with `data`, or removed for `None`.
    RunValue { name: String, data: Option<String> },
    /// The file at `path`: written with `contents`, or removed for `None`.
    File {
        path: PathBuf,
        contents: Option<String>,
    },
}

/// Why an entry could not be planned, written or turned on. The `Display` text is plain English;
/// an application words its own from the variant.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The identity or the command is not something an entry can hold: the reason.
    Invalid(&'static str),
    /// macOS: the program is not the executable of a `.app` bundle.
    NotInBundle,
    /// macOS: the bundle runs from a place that is gone at the next sign-in
    /// ([`Blocker::Translocated`] or [`Blocker::ReadOnlyVolume`]).
    Bundle(Blocker),
    /// The place of the entries cannot be told ([`Target::here`] gave `None`).
    NoPlace,
    /// The plan's kind of entry does not exist on this system (a Run value off Windows).
    Unsupported,
    /// Reading or writing a file failed.
    Io(io::Error),
    /// The registry or `launchctl` refused: what it said.
    System(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Invalid(why) => write!(f, "the sign-in entry is not valid: {why}"),
            Error::NotInBundle => f.write_str(
                "the app is not running from its .app bundle, so it cannot start at sign-in",
            ),
            Error::Bundle(blocker) => write!(f, "{blocker}"),
            Error::NoPlace => f.write_str("the folder of the sign-in entries cannot be found"),
            Error::Unsupported => f.write_str("this kind of sign-in entry does not exist here"),
            Error::Io(e) => write!(f, "the sign-in entry could not be written: {e}"),
            Error::System(what) => write!(f, "the system refused the sign-in entry: {what}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Error {
        Error::Io(e)
    }
}

/// The program an entry should start for this process: on Linux the AppImage it runs from, when
/// it does (`$APPIMAGE`, an existing file: the mount point `current_exe` gives changes every
/// run), else `current_exe`. `None` when the system cannot tell.
pub fn launcher() -> Option<PathBuf> {
    #[cfg(all(unix, not(target_os = "macos")))]
    if let Some(image) = crate::appimage::path() {
        return Some(image);
    }
    std::env::current_exe().ok()
}

/// What turning `id`'s entry in `target` on (`Some(command)`) or off (`None`) writes. Pure: the
/// same on every host, so a test checks a Windows value on a Mac.
///
/// - [`Target::RunValue`]: the value named [`Identity::name`], with the program in double quotes
///   and each argument quoted as Windows' `CommandLineToArgvW` reads it back. The program must be
///   a drive path (`C:\...`) or a share (`\\server\...`) and hold no `"`.
/// - [`Target::LaunchAgents`]: `<id>.plist`, the XML written here with `&`, `<`, `>`, `"` and `'`
///   escaped. The program must start with `/`.
/// - [`Target::XdgAutostart`]: `<id>.desktop`, `Exec=` quoted as the Desktop Entry specification
///   says (an argument with a space or a reserved character in double quotes, `"`, `` ` ``, `$`
///   and `\` escaped inside, `%` doubled, then the backslashes doubled again for the file's string
///   rule). The program must start with `/`.
///
/// [`Error::Invalid`] for a program or an argument that is not valid Unicode, holds a control
/// character, or a program that is not absolute in the target's sense.
pub fn plan(target: &Target, id: &Identity, command: Option<&Command>) -> Result<Plan, Error> {
    let words = command.map(text::words).transpose()?;
    Ok(match target {
        Target::RunValue => Plan::RunValue {
            name: id.name.clone(),
            data: words
                .map(|(program, args)| text::run_value(program, &args))
                .transpose()?,
        },
        Target::LaunchAgents(_) => Plan::File {
            path: target.file(id).expect("a folder target has a file"),
            contents: words
                .map(|(program, args)| text::launch_agent(&id.id, program, &args))
                .transpose()?,
        },
        Target::XdgAutostart(_) => Plan::File {
            path: target.file(id).expect("a folder target has a file"),
            contents: words
                .map(|(program, args)| text::desktop_entry(&id.name, program, &args))
                .transpose()?,
        },
    })
}

/// What an entry means for the program `exe`. `entry` is the entry as [`read`] gives it (the Run
/// value's data, or the file's text; `None` when there is none), and `turned_off` whether the
/// system says the user turned it off elsewhere (Task Manager's Startup apps, Login Items; the
/// Linux entry says it in its own text, which this reads). Pure.
///
/// The order: no entry is [`State::Off`]; an entry of another program is [`State::Other`], whether
/// or not it is turned off; this program's entry is [`State::Disabled`] when turned off, else
/// [`State::Ours`].
pub fn classify(target: &Target, entry: Option<&str>, turned_off: bool, exe: &Path) -> State {
    let Some(entry) = entry else {
        return State::Off;
    };
    let (program, off_inside) = match target {
        Target::RunValue => (text::run_value_program(entry), false),
        Target::LaunchAgents(_) => (text::launch_agent_program(entry), false),
        Target::XdgAutostart(_) => {
            let fields = text::desktop_fields(entry);
            (fields.program, fields.hidden)
        }
    };
    let Some(program) = program else {
        return State::Other(String::new());
    };
    let exe = exe.to_string_lossy();
    let same = match target {
        Target::RunValue => {
            let norm = |s: &str| s.replace('/', "\\").to_lowercase();
            norm(&program) == norm(&exe)
        }
        _ => program == exe,
    };
    if !same {
        State::Other(program)
    } else if turned_off || off_inside {
        State::Disabled
    } else {
        State::Ours
    }
}

/// The entry of `id` in `target` as text: the Run value's data, or the file's contents. `None`
/// when there is none (and for a Run value off Windows). `Some("")` for one that is there and
/// cannot be read as text (a folder of that name, a file that is not UTF-8, no permission), which
/// [`classify`] gives as [`State::Other`] with an empty program.
pub fn read(target: &Target, id: &Identity) -> Option<String> {
    match target.file(id) {
        Some(path) => match std::fs::read(&path) {
            Ok(bytes) => Some(String::from_utf8(bytes).unwrap_or_default()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(_) => std::fs::symlink_metadata(&path).ok().map(|_| String::new()),
        },
        None => {
            #[cfg(windows)]
            {
                windows::read_string(RUN_KEY, &id.name)
            }
            #[cfg(not(windows))]
            {
                None
            }
        }
    }
}

/// Writes `plan` and nothing else: the Run value set or removed, or the file written (its folder
/// made, the text written beside it and renamed over it, so a reader never sees half) or removed.
/// Removing what is not there is not an error. It does not clear a "turned off" and does not run
/// `launchctl`: [`set`] does that, for a user's own switch. An application that rewrites its
/// entry for another reason (it moved) uses this, and so keeps the user's choice.
///
/// [`Error::Unsupported`] for a Run value off Windows; [`Error::Io`] or [`Error::System`] when the
/// system refused.
pub fn apply(plan: &Plan) -> Result<(), Error> {
    match plan {
        Plan::File { path, contents } => match contents {
            Some(contents) => write_whole(path, contents.as_bytes()).map_err(Error::Io),
            None => match std::fs::remove_file(path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(Error::Io(e)),
                _ => Ok(()),
            },
        },
        Plan::RunValue { name, data } => {
            #[cfg(windows)]
            {
                windows::set_string(RUN_KEY, name, data.as_deref())
            }
            #[cfg(not(windows))]
            {
                let _ = (name, data);
                Err(Error::Unsupported)
            }
        }
    }
}

/// What this system's entry of `id` is for the program `exe` (usually [`launcher`]). Reads the
/// registry, the file, and on macOS `launchctl print-disabled` (a time limit of
/// [`LAUNCHCTL_TIMEOUT`]; no answer reads as not turned off). [`State::Off`] when the place of the
/// entries cannot be told.
pub fn state(id: &Identity, exe: &Path) -> State {
    let Some(target) = Target::here() else {
        return State::Off;
    };
    let entry = read(&target, id);
    let turned_off = entry.is_some() && turned_off(id);
    classify(&target, entry.as_deref(), turned_off, exe)
}

/// Turns this system's entry of `id` on, starting `command`, or off for `None`: the user's own
/// switch. Turning it on also takes back a "turned off" the user set elsewhere (the Startup
/// approved value is removed; `launchctl enable` on macOS; the Linux file is written whole, so
/// `Hidden` goes). Turning it off removes the entry.
///
/// On macOS turning on is refused, before anything is written, for a program that is not in a
/// `.app` bundle ([`Error::NotInBundle`]) or whose bundle is translocated or on a read-only volume
/// ([`Error::Bundle`]). When `launchctl enable` fails or times out the plist is written already
/// and the error is [`Error::System`].
pub fn set(id: &Identity, command: Option<&Command>) -> Result<(), Error> {
    let target = Target::here().ok_or(Error::NoPlace)?;
    let plan = plan(&target, id, command)?;
    #[cfg(target_os = "macos")]
    if let Some(command) = command {
        macos::check_bundle(command.program())?;
    }
    apply(&plan)?;
    if command.is_some() {
        turn_on_elsewhere(id)?;
    }
    Ok(())
}

#[cfg(windows)]
fn turned_off(id: &Identity) -> bool {
    windows::read_binary(STARTUP_APPROVED_KEY, &id.name).is_some_and(|b| text::approved_off(&b))
}

#[cfg(target_os = "macos")]
fn turned_off(id: &Identity) -> bool {
    macos::print_disabled().is_some_and(|out| text::launchctl_disabled(&out, &id.id))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn turned_off(_id: &Identity) -> bool {
    false
}

#[cfg(windows)]
fn turn_on_elsewhere(id: &Identity) -> Result<(), Error> {
    windows::delete_value(STARTUP_APPROVED_KEY, &id.name)
}

#[cfg(target_os = "macos")]
fn turn_on_elsewhere(id: &Identity) -> Result<(), Error> {
    macos::enable(&id.id)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn turn_on_elsewhere(_id: &Identity) -> Result<(), Error> {
    Ok(())
}

/// Writes `bytes` to `path` whole: its folder made, a hidden file beside it written with mode
/// 0644 less the umask on Unix, never group- or other-writable (launchd refuses a LaunchAgent
/// that group or others can write), flushed to the disk, and renamed over it.
fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    std::fs::create_dir_all(dir)?;
    let mut temp = OsString::from(".");
    temp.push(name);
    temp.push(format!(".{}.tmp", std::process::id()));
    let temp = dir.join(temp);
    let written = write_new(&temp, bytes).and_then(|()| std::fs::rename(&temp, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written
}

/// Writes `bytes` to a new file at `path` (mode 0644 less the umask on Unix) and flushes it to
/// the disk.
fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    // A new file, so its mode is 0644 with the umask's bits taken away (never more): a
    // temporary file left from before goes first rather than keep its own mode.
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o644);
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

#[cfg(test)]
mod tests;

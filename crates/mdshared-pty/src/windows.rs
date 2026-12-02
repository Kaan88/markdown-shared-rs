//! ConPTY: two pipes, a pseudo-console between them, and a process attached to it.
//!
//! Three threads per terminal: one reads the output pipe, one writes the input pipe, one waits
//! for the process. The pseudo-console is closed by the waiting thread when the process ends
//! (a dropped handle terminates the process first); closing it is what makes the output pipe
//! end, and it ends any other program still attached to the console.
//!
//! The command line is built here too ([`command_line`]). The program is found once
//! ([`resolve`]) and started by that full path. A `.cmd` or `.bat` is started through the
//! system folder's `cmd.exe`, never one the program's environment names, and whatever `cmd.exe`
//! would read otherwise than as it stands, in an argument or in the file's path, is refused
//! rather than quoted.

use crate::{Command, Exit, Shared};
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString, c_void};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0};
use windows_sys::Win32::Storage::FileSystem::{ReadFile, WriteFile};
use windows_sys::Win32::System::Console::{
    COORD, ClosePseudoConsole, CreatePseudoConsole, HPCON, ResizePseudoConsole,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows_sys::Win32::System::Threading::{
    CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DeleteProcThreadAttributeList,
    EXTENDED_STARTUPINFO_PRESENT, GetExitCodeProcess, INFINITE, InitializeProcThreadAttributeList,
    LPPROC_THREAD_ATTRIBUTE_LIST, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, PROCESS_INFORMATION,
    STARTF_USESTDHANDLES, STARTUPINFOEXW, TerminateProcess, UpdateProcThreadAttribute,
    WaitForSingleObject,
};

/// A handle this crate owns and closes.
struct Owned(HANDLE);

// SAFETY: a kernel handle is a process-wide name for an object; it may be used and closed from
// any thread, and the calls made on these (ReadFile, WriteFile, WaitForSingleObject,
// TerminateProcess) are themselves safe to make from several threads.
unsafe impl Send for Owned {}
// SAFETY: as above; nothing is reached through the handle without a system call.
unsafe impl Sync for Owned {}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreatePipe or CreateProcessW, is owned by this value
        // alone and is closed exactly once, here.
        unsafe { CloseHandle(self.0) };
    }
}

/// The pseudo-console. Dropping it closes it.
struct Console(HPCON);

// SAFETY: an HPCON is a handle like the others; ResizePseudoConsole and ClosePseudoConsole may
// be called from any thread, and the Mutex around it keeps a resize from racing the close.
unsafe impl Send for Console {}

impl Drop for Console {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreatePseudoConsole and is closed exactly once, here.
        unsafe { ClosePseudoConsole(self.0) };
    }
}

/// The system side of a [`crate::Pty`].
pub(crate) struct Inner {
    /// `None` once closed, by the end of the process or by [`Inner::close`].
    console: Arc<Mutex<Option<Console>>>,
    process: Arc<Owned>,
}

impl Inner {
    pub(crate) fn resize(&self, cols: u16, rows: u16) -> io::Result<()> {
        let guard = self.console.lock().unwrap_or_else(|e| e.into_inner());
        let Some(console) = guard.as_ref() else {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "the terminal is closed",
            ));
        };
        // SAFETY: the console is open: it is closed only by taking it out of this Mutex, which
        // is held here.
        let hr = unsafe { ResizePseudoConsole(console.0, coord(cols, rows)) };
        if hr < 0 { Err(hresult(hr)) } else { Ok(()) }
    }

    pub(crate) fn kill(&self) -> io::Result<()> {
        // SAFETY: the process handle is open for as long as this Arc lives.
        if unsafe { TerminateProcess(self.process.0, 1) } == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    /// Ends the program, then closes the console on whatever else is still attached to it.
    ///
    /// The program is terminated first. `ClosePseudoConsole` only sends `CTRL_CLOSE_EVENT` to
    /// what is attached, and before Windows 11 24H2 (build 26100) it "will wait indefinitely
    /// for the pseudoconsole to exit" (Microsoft's `ClosePseudoConsole` page, Remarks). A
    /// program may sit out that event (measured: `cmd.exe` waiting in `pause` outlived it by
    /// more than 30 seconds), so closing first could hang the caller on those systems until
    /// the program ended of its own accord.
    ///
    /// The console is not closed on the caller's thread when it can be helped: once the
    /// program has ended, the waiting thread closes it (as it does for a program that ends by
    /// itself), so a grandchild that ignores the close event holds up that thread and not the
    /// caller. Only when terminating fails while the program still runs is the console closed
    /// here, so that the program is still asked to end.
    pub(crate) fn close(&self) {
        // SAFETY: the process handle is open for as long as this Arc lives. On a process that
        // has ended the call fails and changes nothing.
        let terminated = unsafe { TerminateProcess(self.process.0, 1) } != 0;
        // SAFETY: as above; a zero timeout only asks whether the process has ended.
        let ended = unsafe { WaitForSingleObject(self.process.0, 0) } == WAIT_OBJECT_0;
        if !terminated && !ended {
            self.close_console();
        }
    }

    fn close_console(&self) {
        let console = self
            .console
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        // Dropped outside the lock: before Windows 11 24H2 the close waits for the console
        // to finish, which needs the output to be read, which the reading thread does.
        drop(console);
    }
}

fn coord(cols: u16, rows: u16) -> COORD {
    COORD {
        X: cols.min(i16::MAX as u16) as i16,
        Y: rows.min(i16::MAX as u16) as i16,
    }
}

fn hresult(hr: i32) -> io::Error {
    io::Error::other(format!(
        "the pseudo-console call failed (HRESULT {:#010X})",
        hr as u32
    ))
}

fn pipe() -> io::Result<(Owned, Owned)> {
    let mut read: HANDLE = null_mut();
    let mut write: HANDLE = null_mut();
    // SAFETY: both out-pointers are valid for the call; no security attributes, so the handles
    // are not inheritable, which is right: the pseudo-console duplicates what it needs.
    if unsafe { CreatePipe(&mut read, &mut write, null(), 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((Owned(read), Owned(write)))
}

pub(crate) fn spawn(
    command: &Command,
    cols: u16,
    rows: u16,
    shared: Arc<Shared>,
    input: mpsc::Receiver<Vec<u8>>,
) -> io::Result<(Inner, u32)> {
    let env = environment(&command.env);
    let (application, mut line) = command_line(command, &env)?;
    let application = wide(application.as_os_str())?;
    let block = env_block(&env)?;
    let cwd = match &command.cwd {
        Some(dir) => Some(wide(dir.as_os_str())?),
        None => None,
    };

    let (in_read, in_write) = pipe()?;
    let (out_read, out_write) = pipe()?;

    // SAFETY: an all-zero HPCON is a valid "no handle" value to be overwritten by the call.
    let mut hpc: HPCON = unsafe { std::mem::zeroed() };
    // SAFETY: both pipe handles are open, and `hpc` is a valid out-pointer.
    let hr = unsafe { CreatePseudoConsole(coord(cols, rows), in_read.0, out_write.0, 0, &mut hpc) };
    if hr < 0 {
        return Err(hresult(hr));
    }
    let console = Console(hpc);

    // The attribute list that hands the console to the new process. Its size is the system's
    // to say; the buffer is of usize so that it is aligned for whatever the list holds.
    let mut size = 0usize;
    // SAFETY: the documented way to ask for the size: a null list, and the call fails with
    // the size written.
    unsafe { InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut size) };
    let mut buffer = vec![0usize; size.div_ceil(size_of::<usize>()).max(1)];
    let list = buffer.as_mut_ptr() as LPPROC_THREAD_ATTRIBUTE_LIST;
    // SAFETY: `list` points at `size` writable bytes, as the call above asked for.
    if unsafe { InitializeProcThreadAttributeList(list, 1, 0, &mut size) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the list was initialized just above; for this attribute the value is the console
    // handle itself and the size that of the handle, as CreatePseudoConsole's documentation
    // says; the console outlives the list.
    let updated = unsafe {
        UpdateProcThreadAttribute(
            list,
            0,
            PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
            console.0 as *const c_void,
            size_of::<HPCON>(),
            null_mut(),
            null(),
        )
    };
    if updated == 0 {
        let error = io::Error::last_os_error();
        // SAFETY: the list was initialized and is deleted once.
        unsafe { DeleteProcThreadAttributeList(list) };
        return Err(error);
    }

    // SAFETY: both are plain C structs for which all-zero is a valid value.
    let mut startup: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    // Without this a caller whose own output is redirected (a test runner, a program started
    // from an editor) would pass its redirected handles on, and the program would write there
    // and not to the console.
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.StartupInfo.hStdInput = INVALID_HANDLE_VALUE;
    startup.StartupInfo.hStdOutput = INVALID_HANDLE_VALUE;
    startup.StartupInfo.hStdError = INVALID_HANDLE_VALUE;
    startup.lpAttributeList = list;
    // SAFETY: as above.
    let mut info: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };

    // SAFETY: every pointer is to a NUL-terminated buffer that lives across the call (the
    // command line is mutable, as the call requires); the environment block is UTF-16 and ends
    // with two NULs, matching CREATE_UNICODE_ENVIRONMENT; the startup structure is the extended
    // one, matching EXTENDED_STARTUPINFO_PRESENT, with an initialized attribute list.
    let created = unsafe {
        CreateProcessW(
            application.as_ptr(),
            line.as_mut_ptr(),
            null(),
            null(),
            0,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT,
            block.as_ptr() as *const c_void,
            cwd.as_ref().map_or(null(), |c| c.as_ptr()),
            &startup.StartupInfo,
            &mut info,
        )
    };
    let error = io::Error::last_os_error();
    // SAFETY: the list was initialized and is deleted once, after its only use.
    unsafe { DeleteProcThreadAttributeList(list) };
    if created == 0 {
        return Err(error);
    }
    drop(Owned(info.hThread));
    let process = Arc::new(Owned(info.hProcess));
    // The console has its own copies of these two ends. Ours must go, or the output pipe
    // would never end.
    drop(in_read);
    drop(out_write);

    let console = Arc::new(Mutex::new(Some(console)));

    let reader = shared.clone();
    thread::Builder::new()
        .name("pty-read".into())
        .spawn(move || {
            // The whole handle moves in, so that it is closed when this thread ends.
            let out_read = out_read;
            let mut buffer = vec![0u8; 64 * 1024];
            loop {
                let mut n = 0u32;
                // SAFETY: the buffer is valid for its length, `n` for the count, and the handle is
                // owned by this thread.
                let ok = unsafe {
                    ReadFile(
                        out_read.0,
                        buffer.as_mut_ptr(),
                        buffer.len() as u32,
                        &mut n,
                        null_mut(),
                    )
                };
                if ok == 0 || n == 0 {
                    break;
                }
                // When the handle is gone the bytes are dropped, and reading goes on so that the
                // console can finish closing.
                reader.push(&buffer[..n as usize]);
            }
            reader.end_of_output();
        })?;

    thread::Builder::new()
        .name("pty-write".into())
        .spawn(move || {
            let in_write = in_write;
            for chunk in input {
                let mut rest = &chunk[..];
                while !rest.is_empty() {
                    let mut n = 0u32;
                    let len = rest.len().min(u32::MAX as usize) as u32;
                    // SAFETY: `rest` is valid for `len` bytes, `n` for the count, and the handle is
                    // owned by this thread.
                    if unsafe { WriteFile(in_write.0, rest.as_ptr(), len, &mut n, null_mut()) } == 0
                        || n == 0
                    {
                        return;
                    }
                    rest = &rest[n as usize..];
                }
            }
        })?;

    let waited = process.clone();
    let closing = console.clone();
    thread::Builder::new()
        .name("pty-wait".into())
        .spawn(move || {
            let mut code = 0u32;
            // SAFETY: the process handle is open for as long as this thread's Arc lives.
            unsafe { WaitForSingleObject(waited.0, INFINITE) };
            // SAFETY: as above; `code` is a valid out-pointer.
            unsafe { GetExitCodeProcess(waited.0, &mut code) };
            shared.exited(Exit {
                code: Some(code),
                signal: None,
            });
            // Closing the console is what ends the output pipe, and so the reading thread.
            let console = closing.lock().unwrap_or_else(|e| e.into_inner()).take();
            drop(console);
        })?;

    Ok((Inner { console, process }, info.dwProcessId))
}

/// A NUL-terminated UTF-16 copy. A NUL inside is refused: the system would cut the text there.
fn wide(text: &OsStr) -> io::Result<Vec<u16>> {
    let mut w: Vec<u16> = text.encode_wide().collect();
    if w.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a NUL inside a name or an argument",
        ));
    }
    w.push(0);
    Ok(w)
}

/// The environment the program gets: the caller's, with the command's changes. Keyed by the
/// name in upper case, as Windows treats names without regard to case and wants the block
/// sorted so.
pub(crate) fn environment(
    changes: &[(OsString, Option<OsString>)],
) -> BTreeMap<String, (OsString, OsString)> {
    let mut env = BTreeMap::new();
    for (name, value) in std::env::vars_os() {
        env.insert(name.to_string_lossy().to_uppercase(), (name, value));
    }
    for (name, value) in changes {
        let key = name.to_string_lossy().to_uppercase();
        match value {
            Some(value) => env.insert(key, (name.clone(), value.clone())),
            None => env.remove(&key),
        };
    }
    env
}

/// The block CreateProcessW takes: `name=value` strings, each ended by a NUL, and one more NUL.
pub(crate) fn env_block(env: &BTreeMap<String, (OsString, OsString)>) -> io::Result<Vec<u16>> {
    let mut block = Vec::new();
    for (name, value) in env.values() {
        let name: Vec<u16> = name.encode_wide().collect();
        let value: Vec<u16> = value.encode_wide().collect();
        if name.is_empty() || name.contains(&0) || value.contains(&0) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a NUL inside an environment variable",
            ));
        }
        block.extend(name);
        block.push(b'=' as u16);
        block.extend(value);
        block.push(0);
    }
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    Ok(block)
}

/// The application to start and its command line (NUL-terminated). A `.cmd` or `.bat` becomes
/// `cmd.exe /d /v:off /s /c ""<file>" "<argument>" ..."`, started from the Windows system
/// folder, with `<file>` the full path that [`resolve`] found.
///
/// The batch file's interpreter is the `cmd.exe` of the system folder and never the one the
/// program's environment names (`COMSPEC`, or a `cmd.exe` on its `PATH`): an application may
/// let a project choose the program's environment, and that must not choose what runs a file
/// the application trusts. `/d` skips the `AutoRun` commands of the registry, which would run
/// before the file; `/v:off` keeps delayed expansion off even where the registry turns it on,
/// so that a `!` in an argument or in the file's path reaches the file as it is.
///
/// `InvalidInput` for what `cmd.exe` would read otherwise than as it stands: a quote, a percent
/// sign, a line break or a NUL in an argument or in the file's full path (a folder named
/// `%NAME%` would be expanded inside the quotes and name another file), and a `\\?\` name that
/// ends in spaces or dots (see [`script_name`]).
pub(crate) fn command_line(
    command: &Command,
    env: &BTreeMap<String, (OsString, OsString)>,
) -> io::Result<(PathBuf, Vec<u16>)> {
    let path = env.get("PATH").map(|(_, v)| v.clone()).unwrap_or_default();
    let found = resolve(&command.program, &path, command.cwd.as_deref())?;
    let mut line: Vec<u16> = Vec::new();
    let Some(script) = script_name(&found)? else {
        quote(&command.program, &mut line);
        for arg in &command.args {
            line.push(b' ' as u16);
            quote(arg, &mut line);
        }
        if line.contains(&0) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a NUL inside a name or an argument",
            ));
        }
        line.push(0);
        return Ok((found, line));
    };

    // cmd.exe reads its line by rules of its own, which no quoting makes safe for every text.
    // What cannot be passed safely is refused, not guessed at. Inside quotes it still expands
    // `%NAME%` (and `!NAME!` with delayed expansion, which `/v:off` below turns off), a quote
    // ends the quoted part and a line break ends the command.
    let unsafe_for_cmd = |text: &OsStr| {
        text.encode_wide()
            .any(|c| matches!(c, 0x22 | 0x25 | 0x0A | 0x0D | 0))
    };
    if unsafe_for_cmd(script.as_os_str()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a quote, a percent sign or a line break in the path of a .cmd or .bat file",
        ));
    }
    for arg in &command.args {
        if unsafe_for_cmd(arg) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a quote, a percent sign or a line break in an argument of a .cmd or .bat file",
            ));
        }
    }
    let shell = system_folder()?.join("cmd.exe");
    line.extend("cmd.exe /d /v:off /s /c \"".encode_utf16());
    line.push(b'"' as u16);
    line.extend(script.as_os_str().encode_wide());
    line.push(b'"' as u16);
    for arg in &command.args {
        line.push(b' ' as u16);
        line.push(b'"' as u16);
        line.extend(arg.encode_wide());
        line.push(b'"' as u16);
    }
    line.push(b'"' as u16);
    if line.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a NUL inside a name or an argument",
        ));
    }
    line.push(0);
    Ok((shell, line))
}

/// `file` named as the system opens it, when it is a `.cmd` or `.bat` (in any case); `Ok(None)`
/// for any other file. Windows drops a name's trailing spaces and dots when it opens the file
/// (`tool.cmd ` and `tool.cmd.` are `tool.cmd`) and starts a batch file through `cmd.exe`
/// whatever it was called, so the extension is read with them taken off. Read otherwise, such a
/// name would get the C runtime's quoting, which `cmd.exe` does not follow, and an `&` in an
/// argument would run a command of its own.
///
/// A `\\?\` path is the exception: there the system takes the name as it stands, so `v.cmd.`
/// is a file of its own beside `v.cmd`, and the name without its ending would be another file
/// than the one found. Such a batch name is refused (`InvalidInput`), not guessed at. (`cmd.exe`
/// does not run a `\\?\` path at all, measured on Windows 11, so nothing that worked is lost.)
fn script_name(file: &Path) -> io::Result<Option<PathBuf>> {
    let Some(name) = file.file_name() else {
        return Ok(None);
    };
    let name: Vec<u16> = name.encode_wide().collect();
    let end = name
        .iter()
        .rposition(|&c| c != b'.' as u16 && c != b' ' as u16)
        .map_or(0, |i| i + 1);
    let trimmed = OsString::from_wide(&name[..end]);
    let is_script = Path::new(&trimmed).extension().is_some_and(|extension| {
        extension.eq_ignore_ascii_case("cmd") || extension.eq_ignore_ascii_case("bat")
    });
    if !is_script {
        return Ok(None);
    }
    let verbatim = matches!(
        file.components().next(),
        Some(Component::Prefix(prefix)) if prefix.kind().is_verbatim()
    );
    if verbatim && end < name.len() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a .cmd or .bat file named by a \\\\?\\ path that ends in spaces or dots",
        ));
    }
    Ok(Some(file.with_file_name(&trimmed)))
}

/// The Windows system folder (`GetSystemDirectoryW`), such as `C:\Windows\System32`. It does
/// not depend on any environment variable, the program's or the caller's.
fn system_folder() -> io::Result<PathBuf> {
    let mut buffer = vec![0u16; 260];
    // The answer is the length without the NUL when it fits, and the size needed with the NUL
    // when it does not; a folder that grew between two calls only takes one more round.
    for _ in 0..4 {
        let size = buffer.len().min(u32::MAX as usize) as u32;
        // SAFETY: the buffer is valid for writing `size` UTF-16 units, as the call is told.
        let n = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), size) } as usize;
        if n == 0 {
            return Err(io::Error::last_os_error());
        }
        if n < buffer.len() {
            buffer.truncate(n);
            return Ok(PathBuf::from(OsString::from_wide(&buffer)));
        }
        buffer.resize(n, 0);
    }
    Err(io::Error::other("the system folder could not be read"))
}

/// Finds the program's file and gives its full path. A name with a folder in it is taken as it
/// is (relative to `cwd` when there is one); a bare name is looked for in each folder of
/// `path`. A name without an extension is tried as `.exe`, `.com`, `.cmd`, `.bat`, in that
/// order, in each folder. A name with one (`tool.exe`, also a versioned `python3.12`) is tried
/// as it is, then with `.exe` and `.com` added (`python3.12.exe`), and never with `.cmd` or
/// `.bat` added: an absent `tool.exe` is not found as a `tool.exe.cmd` beside it, which would
/// have run a batch file where a program was named.
///
/// The path is made full (`std::path::absolute`) against the caller's working folder, where it
/// was looked for: a relative `PATH` entry or `cwd` would otherwise be read again by `cmd.exe`
/// from the program's own working folder, and could there name another file.
pub(crate) fn resolve(program: &OsStr, path: &OsStr, cwd: Option<&Path>) -> io::Result<PathBuf> {
    let missing = || {
        io::Error::new(
            io::ErrorKind::NotFound,
            format!("the program {} was not found", program.to_string_lossy()),
        )
    };
    if program.is_empty() {
        return Err(missing());
    }
    let given = Path::new(program);
    let candidates = |base: &Path| -> Vec<PathBuf> {
        let with = |ext: &str| {
            let mut name = base.as_os_str().to_os_string();
            name.push(".");
            name.push(ext);
            PathBuf::from(name)
        };
        if base.extension().is_some() {
            return vec![base.to_path_buf(), with("exe"), with("com")];
        }
        ["exe", "com", "cmd", "bat"].into_iter().map(with).collect()
    };
    let has_folder = given.components().count() > 1 || given.is_absolute();
    let found = if has_folder {
        let base = match cwd {
            Some(dir) if given.is_relative() => dir.join(given),
            _ => given.to_path_buf(),
        };
        candidates(&base).into_iter().find(|c| c.is_file())
    } else {
        std::env::split_paths(path)
            .filter(|dir| !dir.as_os_str().is_empty())
            .find_map(|dir| {
                candidates(&dir.join(given))
                    .into_iter()
                    .find(|c| c.is_file())
            })
    };
    std::path::absolute(found.ok_or_else(missing)?)
}

/// Appends one argument, quoted as the C runtime's argument parser (and so nearly every
/// program) reads it back: quotes around anything with a space, a tab or a quote in it or
/// nothing in it, a backslash before each quote, and the backslashes before a quote doubled.
pub(crate) fn quote(arg: &OsStr, line: &mut Vec<u16>) {
    const QUOTE: u16 = b'"' as u16;
    const BACKSLASH: u16 = b'\\' as u16;
    let units: Vec<u16> = arg.encode_wide().collect();
    let plain = !units.is_empty()
        && !units
            .iter()
            .any(|&c| c == b' ' as u16 || c == b'\t' as u16 || c == QUOTE);
    if plain {
        line.extend(units);
        return;
    }
    line.push(QUOTE);
    let mut backslashes = 0usize;
    for c in units {
        if c == BACKSLASH {
            backslashes += 1;
            continue;
        }
        if c == QUOTE {
            line.extend(std::iter::repeat_n(BACKSLASH, backslashes * 2 + 1));
        } else {
            line.extend(std::iter::repeat_n(BACKSLASH, backslashes));
        }
        backslashes = 0;
        line.push(c);
    }
    line.extend(std::iter::repeat_n(BACKSLASH, backslashes * 2));
    line.push(QUOTE);
}

/// The quoted line as text, for the tests.
#[cfg(test)]
pub(crate) fn quoted(args: &[&str]) -> String {
    let mut line = Vec::new();
    for (i, arg) in args.iter().enumerate() {
        if i > 0 {
            line.push(b' ' as u16);
        }
        quote(OsStr::new(arg), &mut line);
    }
    String::from_utf16_lossy(&line)
}

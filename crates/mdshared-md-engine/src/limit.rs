//! The engine's limit on its own memory, set once at startup, before the first job is read.
//!
//! The engine draws documents it did not write: an SVG with nested `<use>` or a huge filter can
//! ask for gigabytes long before the viewer's 5 s deadline kills it. With a limit, such a job
//! fails its allocation: the drawing code may turn that into a failed reply, and otherwise Rust
//! aborts the process, which the viewer sees as a closed pipe and draws as a placeholder.
//!
//! The engine sets the limit on itself rather than the viewer setting it at spawn time: the
//! viewer's standard `Command` cannot put a process into a job object before it runs (that needs
//! a suspended start), and setting it here, before any input is read, leaves no moment in which
//! a job runs without it. The viewer chooses the size with the `--memory-limit=<bytes>` argument.
//!
//! - **Windows:** a job object with `JOB_OBJECT_LIMIT_PROCESS_MEMORY`, which bounds the memory the
//!   process commits (its private bytes; mapped font files do not count). Windows 8 and later
//!   allow a process already in a job (a terminal's, a test runner's) to join a nested one.
//! - **Unix:** `setrlimit(RLIMIT_DATA)`, soft and hard, never above the hard limit there already.
//!   Linux counts the heap and private anonymous mappings (since 4.7), which is where large
//!   allocations go. macOS applies it only to the old `brk` heap, which its allocator does not use,
//!   so there the call succeeds and bounds nothing in practice. `RLIMIT_AS` was not chosen: it
//!   counts every mapped file and reserved stack, so a size safe for the drawing would be a guess.
//!
//! Deliberately not here: no limit on time (the watchdog in `main.rs` does that) or on threads.

/// Limits this process's memory to `bytes`, as the module says. True when the limit is in force;
/// false when the system refused, and the engine then runs without one.
#[cfg(windows)]
pub fn limit_own_memory(bytes: u64) -> bool {
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    let bytes = usize::try_from(bytes).unwrap_or(usize::MAX);
    // SAFETY: no security attributes and no name: a new, unnamed job that only this process holds.
    let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if job.is_null() {
        return false;
    }
    // SAFETY: all-zero is a valid value of this plain C structure: no limits.
    let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY;
    info.ProcessMemoryLimit = bytes;
    // SAFETY: the job handle is open; the pointer and the size are those of `info`, which is the
    // structure this information class takes, and it lives across the call.
    let set = unsafe {
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION as *const c_void,
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    } != 0;
    // SAFETY: the job handle is open, and the current process's pseudo-handle is always valid.
    let assigned = set && unsafe { AssignProcessToJobObject(job, GetCurrentProcess()) } != 0;
    // The job lives on while a process is in it; without the kill-on-close flag, closing the
    // handle ends nothing.
    // SAFETY: the handle came from CreateJobObjectW and is closed once, here.
    unsafe { CloseHandle(job) };
    assigned
}

/// Limits this process's memory to `bytes`, as the module says. True when the limit is in force
/// (on macOS: when it was accepted); false when the system refused.
#[cfg(unix)]
pub fn limit_own_memory(bytes: u64) -> bool {
    let mut current = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: `current` is a valid out-pointer for the call.
    if unsafe { libc::getrlimit(libc::RLIMIT_DATA, &mut current) } != 0 {
        return false;
    }
    let wanted = libc::rlim_t::try_from(bytes).unwrap_or(libc::RLIM_INFINITY);
    let limit = if current.rlim_max == libc::RLIM_INFINITY {
        wanted
    } else {
        wanted.min(current.rlim_max)
    };
    let new = libc::rlimit {
        rlim_cur: limit,
        rlim_max: limit,
    };
    // SAFETY: `new` is an initialized rlimit that lives across the call.
    unsafe { libc::setrlimit(libc::RLIMIT_DATA, &new) == 0 }
}

/// No limit on a system that is neither.
#[cfg(not(any(windows, unix)))]
pub fn limit_own_memory(_bytes: u64) -> bool {
    false
}

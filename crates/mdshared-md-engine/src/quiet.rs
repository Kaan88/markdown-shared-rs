//! Lets the engine end at once when a job ends it.
//!
//! A job that needs more memory than the limit, or nests too deep for the stack, ends the process.
//! Windows Error Reporting then holds the dead process, pipes and all, for some seconds while it
//! writes a report, and the viewer, which waits for the pipe to close, shows its placeholder only
//! after that. Such an end is expected of a document nobody vetted, so the engine asks Windows not
//! to report it. The price: the Windows event log has no entry for an engine that crashed, and
//! no crash dump is written.
//!
//! Deliberately not here: catching the crash. The process still ends, with the same exit code.

/// Turns off Windows' crash report and its error windows for this process, keeping any other
/// error mode it was started with. Does nothing on other systems.
pub fn end_without_a_report() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Diagnostics::Debug::{
            GetErrorMode, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode,
        };
        // SAFETY: both calls only read and set this process's error mode; no pointers are passed.
        unsafe { SetErrorMode(GetErrorMode() | SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX) };
    }
}

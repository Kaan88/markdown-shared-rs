# CS20 Windows executable replacement

The Windows swap gives the installed executable a second name, `<exe>.old`, by creating a hard
link. With both names present, it renames `<exe>.new` over `<exe>` in one
`SetFileInformationByHandle` call, using `FileRenameInfoEx` with the replace and POSIX semantics
flags. If the process dies before the rename, the original still occupies the installed name.
After the rename, the new executable occupies that name and `.old` names the original file that
the running process still uses. Normal cleanup can delete an extra link left before a rename, or
delete the retired original once its process exits.

`selfupdate::swap_in` and `updater::Guarded` use the same swap. A target still needs to allow
delete sharing. On filesystems or Windows versions that cannot do the replacement, the updater
removes any link it prepared and uses the existing sequence of two renames. Read-only targets,
folders, reparse points and alternate streams use that sequence as well. The
two-rename sequence still has a gap between those renames.

If a later companion fails, each file replaced in one step is rolled back in the same way. The
new file gets its staged name back as a hard link before `.old` is renamed over the installed
name. A guarded update still keeps a pre-existing `.old` for a missing target. Each replacement
covers one file. A process killed between companion swaps can leave different versions installed.

## Running image probe

[The standalone probe](../../tests/windows_running_exe_replace.rs) runs a copy of itself from the
installed name, waits for the child to signal readiness and keeps it alive on a pipe. It stages a
second executable with a distinct byte appended to its PE image, tests each API with fresh files,
and starts the replacement after a successful rename. Run it from the repository root on Windows.

```powershell
$probe = Join-Path $env:TEMP 'windows-running-exe-replace.exe'
rustc +1.99.1 --edition 2024 tests/windows_running_exe_replace.rs -o $probe
& $probe (Get-Location).Path
```

On NTFS with Windows build 26300, the probe observed these results.

| Operation on the running executable | Result |
|---|---|
| POSIX rename over its sole name | Win32 error 5 (`ERROR_ACCESS_DENIED`). The same call succeeds after the child exits. |
| POSIX rename with an existing `.old` hard link | Succeeds, keeps the original under `.old`, and leaves the old child running. |
| `ReplaceFileW` without a backup name | Succeeds. |
| `ReplaceFileW` with a backup name | Succeeds and keeps the original under `.old`. |

Microsoft documents `ReplaceFileW` error cases where the replaced file may have already moved to
its backup name. The hard-link approach prepares the backup first and then changes the installed
name with a single rename operation. [ReplaceFileW failure states](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-replacefilew#return-value)

## Verification

The probe and targeted tests passed on Windows with Rust 1.99.1. The native swap test confirmed the
one-step path with a live executable. The fallback test injects Win32 errors 87 and 50 after
preparing the backup. The guarded test blocks delete sharing on the last companion, checks
rollback, and retries and launches the replacement. Workspace Clippy, the combined-feature UI
checks, and the catalogue and unsafe scripts also passed. FAT and older Windows were covered by
error injection only. Local runtime verification covered Windows.

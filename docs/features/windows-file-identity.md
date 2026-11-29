# Windows file identity for filing note parts (`mdshared-app`)

`runs::start_parts` refuses to save a record when the source and a destination, or two
destinations, are hard links to one file. Windows now checks the volume serial number and the
128-bit file ID from `FileIdInfo`, using the older 64-bit index only when `FileIdInfo` is
unsupported. The handle requests no access to the file's contents and shares read, write and
delete access. It does not follow a reparse point in the final path component, though parent
folders still resolve as usual. Unix still compares the device and inode. No public API or
record format changed.

The existing path comparison still applies when a filesystem cannot supply an identity, such
as a network share without file IDs, a ReFS query that returns a zero file ID, or a query that
returns a zero volume serial number. Two different files with identical text still count as
distinct. Explicit NTFS stream paths use only the existing path comparison: separate data
streams can have the same file ID.

**Verification.** On Windows the hard-link test failed before the fix and passed after it.
The filing tests also cover case, verbatim prefixes, `..` and distinct files with identical
bytes. Direct tests cover the 128-bit ID for a file and its hard link, a distinct ID for a copy,
no ID for a named stream, and junctions at the final component and in a parent folder. Unit
tests cover both ID formats and the decision to fall back. The release workspace tests,
formatting, catalogue and all CI Clippy and feature-specific test checks passed.
The host example was not run. No real ReFS volume or network share lacking `FileIdInfo` was used.
Linux and macOS runs, including the Unix device-and-inode check, are left to CI.

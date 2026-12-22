# Named copies and moves after the mdedit #62 review

`moves::copy_in::name_from_title` keeps the source extension and its spelling. An extensionless
source gets a stem with dots replaced by hyphens, so a title such as “Release 1.2” names a copy
of `README` `release-1-2`. Move undo checks that each copy and original have matching extensions
before restoring the original under its recorded name. This covers extensionless dotfiles such
as `.env` as well as `README` and `Makefile`.

`moves::copy_in::plan_named` reserves named destinations before choosing names for the rest of
the run. If link rewriting discovers that one of those destinations has since been occupied,
planning returns `Err(Vec<Refused>)` for the batch with `NameFault::There` at the affected row.
Copies using their source names can still step around named destinations by taking a numbered
name. Exclusive creation checks destinations again when the plan is written.

The shared `library::folder_name` sanitizer marks the Windows device names `COM¹`, `COM²`,
`COM³`, `LPT¹`, `LPT²`, and `LPT³` with an underscore, including when the supplied name has an
extension. `plan_named` rejects an explicit device name with `NameFault::NotAName`. See
[Microsoft's file naming rules](https://learn.microsoft.com/en-us/windows/win32/fileio/naming-a-file#naming-conventions).

The review's follow-ups for redirected parents, macOS Unicode normalization, and 2,000-row
name comparisons are tracked as [F8–F10](../ROADMAP.md#files-and-filing).

## Verification

Five release regressions failed before the fixes and passed afterward on Windows with Rust
1.99.1. They cover naming and undo for `README`, `.env`, and `Makefile`, a destination occupied
between the first name check and link rewriting, and both sanitizing and refusing the six
superscript device names.

The full Windows release workspace run passed 5,748 tests and ignored 154. Its sole failure
was the known `mdshared-md-render` golden for `showcase-light@1.0`, where the page size differed.
The combined UI feature, host-only, and preview-server suites passed 667, 396, and 22 tests,
respectively. Formatting, all five Clippy checks with warnings denied, and the catalogue,
unsafe-use, and app-doc checks passed. Verification was headless on Windows.

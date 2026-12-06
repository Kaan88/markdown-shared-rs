# Atomic exchanges for Unix self-updates

## Linux AppImages

The updater calls the kernel's `renameat2(RENAME_EXCHANGE)` through the existing `libc`
dependency. The installed path names the old or new image throughout the exchange and its
rollback. The updater checks the identities of the exchanged files before it retires the old
image to `.old`. A failed check or retirement reverses the exchange. If a later target fails,
earlier exchanged targets are restored by exchanging them with their `.old` copies.

`EINVAL`, `ENOSYS` and `EXDEV` keep the prior two-rename path available. A crash between
those fallback renames can leave the installed name missing. A crash after an exchange but
before retirement can instead leave the previous image at `.new`. The usual cleanup rules
still apply, including the single-link rule for `.new`. See [AppImage self-update](../LINUX.md#appimage-self-update).

## macOS bundles

Add `features = ["exchange-required"]` to the application's `mdshared-app` dependency to
require `renamex_np(RENAME_SWAP)` on macOS. The feature applies to calls through `install`,
`spawn_install` and `--install-update`. If the volume cannot exchange bundles, the updater
returns an error with the installed bundle still in place and cleans up the failed stage
under the install lock. The default build keeps the two-rename fallback for those volumes.

## Verification

The Linux workspace job runs the real exchange and rollback tests, with injected errors for
the fallback and retirement failure. The macOS workspace job covers the default policy and
reruns the bundle tests with `exchange-required`, including signed bundles and a FAT disk
image. All-targets Clippy from Windows passed for `mdshared-app` and `mdshared-ui` targeting
x86_64 Linux, and for `mdshared-app` with the feature targeting x86_64 macOS. Native Linux and
macOS execution for this change is through CI. No published release or desktop installation
was updated.

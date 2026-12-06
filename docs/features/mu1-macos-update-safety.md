# Safe self-update of a macOS bundle (`mdshared_app::bundle`, `updater`, MU1)

For Sözlük, an unnotarised, ad-hoc signed universal `.app` that is installed by dragging it out
of a `.dmg`. The same code serves mdview and mdedit when they move their pin; they change no line.

## The order of an installation

`updater::install` (and `spawn_install`, and `--install-update`) on a bundle:

1. refuses a translocated, read-only or unwritable copy (`bundle::blocker`);
2. downloads, then checks the size (where the manifest states one) and the SHA-256, before
   anything is written;
3. takes an exclusive `flock` on `.<name>.app.update-lock` beside the bundle, or refuses
   (`updater::clean_up` takes the same lock, so a copy launched during an installation removes
   nothing it is working on);
4. unpacks with `ditto`, takes the bundle of the installed one's name, or the only `.app` there
   is (the reader may have renamed theirs), and asks for `Info.plist` and an executable of the
   running one's name;
5. removes `com.apple.quarantine` from that unpacked copy only, or refuses. Files the updater
   writes should get no such mark (the application does not set `LSFileQuarantineEnabled`;
   libcurl hands the bytes to the process, which writes them), but that was not checked from an
   installed application on a real Mac, and the removal covers a mark from either source: the
   zip's own, or one `ditto` copies from the downloaded archive;
6. runs `codesign --verify --deep --strict` on it and compares its `CFBundleIdentifier` with the
   installed bundle's;
7. writes it through to the disk, then exchanges the two bundles with
   `renamex_np(RENAME_SWAP)`. Where the volume has no such call (`ENOTSUP`, `EINVAL`; a FAT
   image on the macos-15 runner answered `ENOTEMPTY`, taking it for a plain rename, which moves
   nothing here) the default build uses the two renames of `selfupdate::swap_in`, with their
   undo. A crash between those two can leave no bundle of the name. Applications can enable
   [`exchange-required`](selfupdate-unix-exchange.md) to return an install error on those volumes.

The old bundle ends at `<name>.app.old`, as before, until the next launch removes it.

## What changes for mdview and mdedit

Their API calls are the same. A release is now refused if its bundle's signature does not
verify or its identifier differs from the installed one's (both sign ad hoc and have one
identifier each, so their releases pass). A zip whose bundle has another name than the installed
one is now taken if it is the only bundle in it. A copy that cannot take the lock is refused.

## What it does not do

An ad-hoc signature says nothing about who made a bundle: the SHA-256 in the manifest, fetched
over TLS, is the only check of origin. No Developer ID or notarisation check, no request for
administrator rights, no moving of the app to Applications. The second look at the version after
the lock is not made: two copies that update one after the other install the same release twice.

## API added

- `bundle::Blocker` (`Translocated`, `ReadOnlyVolume`, `FolderNotWritable`; non-exhaustive,
  `Display`), `bundle::running_blocker() -> Option<Blocker>`,
  `bundle::blocker(&Path) -> Option<Blocker>` (both always `None` off macOS),
  `bundle::is_translocated(&Path) -> bool`.
- `update::Download::new(url, sha256)`, `with_size(Option<u64>)`, `size() -> Option<u64>`;
  `update::Asset::size() -> Option<u64>`; `update::MAX_SIZE_DIGITS`.
- The manifest key `P.size`.

`Download` and `Asset` gained a private field, so neither can be written as a struct literal
outside the crate any more. No application did (checked on 2026-11-29: mdview, mdedit, Hub,
mdmix, mdplay, Sözlük).

## How an application uses it

```rust
use mdshared_app::{bundle::{self, Blocker}, updater};

match updater::installed_files(&APP) {
    Some(files) => { /* spawn_at_launch, spawn_check, spawn_install as before */ }
    None => match bundle::running_blocker() {
        Some(Blocker::Translocated | Blocker::ReadOnlyVolume) => {
            // "Move Sözlük to Applications first."
        }
        Some(_) => { /* the folder cannot be written */ }
        None => { /* not a bundle: a cargo build */ }
    },
}
```

The release zips the bundle with `ditto -c -k --keepParent`, signed first with
`codesign --force --sign -` (inner executables first, then the bundle), and its manifest is
`<name>-macos.txt` beside the other systems' (`App::manifest_url`).

## The manifest's size

```text
manifest: 1
version: 0.7.0
macos-aarch64.asset: Sozluk-universal.zip
macos-aarch64.url: https://github.com/Kaan88/tdk-sozluk-rs/releases/download/v0.7.0/Sozluk-universal.zip
macos-aarch64.sha256: <64 hex digits>
macos-aarch64.size: 12345678
macos-x86_64.asset: Sozluk-universal.zip
macos-x86_64.url: https://github.com/Kaan88/tdk-sozluk-rs/releases/download/v0.7.0/Sozluk-universal.zip
macos-x86_64.sha256: <the same>
macos-x86_64.size: 12345678
```

**A manifest must not carry `.size` until every reader of it understands it.** Earlier builds of
this crate reject the whole manifest for an unknown key, so adding it to a manifest that released
mdview, mdedit or Hub builds read would stop their update checks. Sözlük's macOS manifest is new
and only Sözlük reads it.

## What was run

- Windows: the manifest, size and path-classification tests, with the crate's other tests.
- CI, macos-15 (Apple Silicon): `bundle/macos_tests.rs` builds small real bundles with `cc`,
  signs them ad hoc, zips them with `ditto` and installs them through `updater::install`; after
  each refusal the old program is run. It also attaches disk images (a read-only one, a FAT one).
- Not run: any real Mac, an Intel Mac, a bundle downloaded by a browser, Gatekeeper's behaviour
  on the first start of an updated copy, and `/Applications` itself (the tests use a temporary
  folder). mdview's end-to-end `tests/mac-update.sh` was not run against this code. See MU2 in
  the roadmap.

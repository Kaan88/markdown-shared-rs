# The updater's cargo-built detection, tightened (`updater::installed_files`)

Review findings C11 and C12 on PR #168 (`c0eb97d`), which made the Windows updater skip an
executable that looks cargo-built. No public item changed; `installed_files` still returns
`None` for a cargo build and the same `Files` for an installed copy.

## C11: where the marker may be

Before, any ancestor folder up to the volume root holding a `CACHEDIR.TAG` whose text contained
"created by cargo" turned self-update off. Someone who could create a file in some ancestor of a
protected install folder could switch its updates off, and the check read nothing about the
executable's own folder. Verdict: confirmed.

Now both must hold: the folder is in cargo's output layout, and the target directory directly
above that layout has cargo's own tag.

- Layout: `<profile>`, `<profile>/deps`, `<profile>/examples`, and cargo 1.100's
  `<profile>/build/<package>/<hash>/out`; the profile folder is in the target directory or one
  folder lower in `<target-triple>`. `release` and `debug` need nothing more; a custom profile must
  also hold cargo's `.fingerprint` folder.
- Tag: `CACHEDIR.TAG` in the target directory only (the profile folder's parent, or its parent's
  parent for a triple), whose first line is `Signature: 8a477f597d28d172789f06886806bc55` and
  whose second starts with cargo's "# This file is a cache directory tag created by cargo".

Cases that change (all on Windows, the only place the check runs):

- A folder not in cargo's layout under a tagged ancestor, for example a `CARGO_TARGET_DIR` that
  holds an executable copied to `<target>/bin` or `<target>/out`: was "built", is now "installed".
- A custom profile folder without `.fingerprint`, or a layout of a cargo older or newer than the
  ones above: was "built" through the ancestor walk, is now "installed".
- A folder named `release`, `debug` or `deps` with no cargo tag above it: was "built" by name
  alone, is now "installed". A genuine cargo build always has the tag, so no genuine case is
  lost (wrong: see the section below); a hand-made `release` folder is no longer special.
- A tag that merely mentions "created by cargo": no longer counts.

## C12: reading the tag

The tag was read whole into memory. Now the file is opened, its type is read from the open
handle, anything but a regular file (a folder, a device) is ignored, and at most 256 bytes are
read. Cargo's tag is about 100 bytes. Verdict: confirmed.

## Tests

`updater_tests.rs`: a genuine layout with cargo's tag counts (every layout above, custom
profile with and without `.fingerprint`); a tag two levels above, or above a non-layout folder,
does not; a lone `release` folder does not; tags without the exact signature or comment do not;
a folder named `CACHEDIR.TAG` is not read; a large file is read only to the bound (the helper
reports the bytes read) and one with the signature after the bound is not detected. The existing
`a_cargo_build_does_not_update_itself` still passes from the real cargo test layout.

Run on Windows: the tests above and the CI checks listed in the pull request. Not run: Linux and
macOS (the check is Windows-only; the helpers compile in tests there but were not run), and the
new tests were not run against the old code (they fail on it by reading: it walked every
ancestor and read the whole file).

## The profile folder's `.cargo-lock` (2026-12-11)

"A genuine cargo build always has the tag" was wrong. Cargo writes `CACHEDIR.TAG` in the
target folder only when it creates that folder itself (`create_dir_all_excluded_from_backups_atomic`
returns at once for a folder that exists), so a `target` made before cargo's first build has
none. With `build.build-dir` set, as on the owner's PC, that is common: `target` holds only the
uplifted binaries, and a script or a test that writes under `target` first leaves it untagged.
`target/release/mdview.exe` then counted as installed.

Seen on Windows with cargo 1.99.1 and 1.100.0, on a throwaway crate, `--release` and a custom
profile, with `build.build-dir` set: a fresh `target` gets the tag, a pre-made one does not;
every profile folder in `target` holds `.cargo-lock` and `.cargo-artifact-lock` in both cases.
In cargo's source (`src/compiler/layout.rs`, tags 0.100.0 and 0.101.0) `Layout::new` opens
`<target>/<profile>/.cargo-lock` for every build unless the folder is on an NFS mount; it has
been there far longer than `.cargo-artifact-lock`, so it is the mark chosen. The build
directory's profile folder holds `.cargo-build-lock` instead, but cargo always creates the build
directory, and its tag, itself; the tag rule still covers binaries there.

So `cargo_built` now also takes a regular file `.cargo-lock` in the profile folder of cargo's
layout (any profile name, since a custom profile's artifact folder holds no `.fingerprint`).
It is not looked for in any other folder: a lock file one or more levels above an install, or
above a folder named `release`, does not count, nor does a folder of that name.

Tests: `an_artifact_folder_with_cargos_lock_counts_as_built_without_a_tag` (fails without the
fix), `a_release_folder_without_cargos_lock_or_tag_is_an_install` and
`a_lock_planted_above_an_install_does_not_disable_updates` (both fail against a check that walks
the ancestors for any entry of that name).

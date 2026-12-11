# Linux (and other non-Windows) support in the shared crates

Written 2026-11-14 on branch `feat/linux` (`7cd6461` when mdedit 0.5.0 and mdview 0.3.0 were
released from it; it is to become `main`). Everything here is under `cfg(not(windows))` (or
`target_os = "linux"`) unless it says otherwise; the Windows paths are unchanged. Both apps use all of
it. Nothing below has run on Windows from this branch: the apps' Windows files were cross-compiled
on Linux and checked under Wine only. Everything marked "run" was run on one machine: CachyOS, KDE
Plasma on Wayland, cargo 1.99, except where sway (headless, in a container) is named.

## What is implemented

| Area | Off Windows | How it was checked |
|---|---|---|
| Downloads (`mdshared-fetch`) | The system libcurl, loaded at run time with `dlopen` (`libcurl.so.4`, then `libcurl.so`; the `libloading` crate). No link-time dependency: without libcurl every download fails as before (`Error::Unsupported`, seen by callers as `State::Failed`). Same contract as WinHTTP: no redirects followed, no cookies/netrc/auth/`Accept-Encoding`, http and https only, TLS verification on, size cap from `Content-Length` and while reading, overall deadline. | The network tests (local TCP server) run on unix; `live_https_badge` (`--ignored`) fetched an https badge. |
| File dialogs (`platform`) | Both apps use these for Open files, Open folder and Save as. `pick_files_async`, `pick_folder_async`, `pick_save_async`: the blocking dialog on a helper thread; one at a time (a second request calls `done` at once with the empty result and returns false). The blocking `pick_files`/`pick_folder` stay for Windows. | Unit test of the one-at-a-time rule; `examples/dialog.rs` run: a portal request was open on the bus while it waited. The apps' dialog flows were not run by hand (not re-checked). |
| Self-update (`mdshared-app`) | `updater::installed_files` checks the executable's kernel mount ID from `/proc/self/fdinfo` against `/proc/self/mountinfo` and `$APPDIR`, and that the AppDir's `AppRun` leads to the file this process executes. For a mounted image it uses the application's inherited AppDir handle and keepalive pipe to find the live FUSE runtime and its open backing file, and it requires the block and inode counts `statvfs` reports for the AppDir to be those of the squashfs superblock inside that file. For extract-and-run the kernel pins the direct parent's executable, so the parent need not keep a separate file descriptor open. A mount source label or filename prefix proves nothing. The swap moves only the file that was verified and the file the updater wrote, and a launch's clean-up takes the installation's lock. | Filesystem staging and recheck tests ran on Windows. The proc fixtures, the superblock reader, the held-file swap and the lock tests are Linux-only: type-checked from Windows, run by CI on Linux. No real AppImage was mounted or updated, so whether a real Type 2 runtime passes these checks is not yet known. |
| Window identity (`window::identify`) | Wayland app id and X11 `WM_CLASS` from the app name; the X11 window icon from PNG bytes. | Used by both apps. Compiles; the identity as the desktop shows it (taskbar name and icon) was not re-checked. |
| Desktop entry (`desktop_entry::ensure`) | From an AppImage: writes `applications/<name>.desktop` and the 256 px icon under `$XDG_DATA_HOME` (or `~/.local/share`) when missing or when the recorded `X-AppImage-Path` differs; never touches an entry without the marker; sets no defaults. | Unit tests with a temp data directory; mdedit run with `$APPIMAGE` set and `XDG_DATA_HOME` on a scratch folder wrote the entry and the icon. |
| Fonts (`mdshared-text`) | `add_fallbacks` (applied by `shared_fonts()`): Windows names first, then Noto/Twemoji/JoyPixels/Symbola, Noto Symbols/Math, DejaVu Sans, and the CJK families, behind the system's fallback for Han, Common, Inherited and Latin. `EMOJI_FAMILIES` for family strings, and `emoji_presentation_runs` / `push_emoji_runs` so that emoji with U+FE0F, keycaps, skin tones and ZWJ sequences draw in colour (see below; both apps call it, the chrome text too; empty on Windows). | `examples/fontprobe.rs` rendered to PNG and looked at. |
| Clipboard and icons (`mdshared-ui`) | The clipboard uses `arboard`, one handle kept for the life of the process; the icons come from a small subset of the Fluent UI System Icons built into the binary. | Copy and paste read back with `xclip` on X11 and between two editor windows (mdedit's HANDOFF); not checked on Wayland. Icons looked at in shots; some were never seen (mdedit's HANDOFF lists them). |
| Hand-off between the apps (`sister`, `single::forward_request`, `place`) | Finding the other app (`$APPIMAGE` neighbours and the `X-AppImage-Path` of its desktop entry among the rules), starting it detached, and sending it a line, a follow update or a window rectangle over the single-instance port. Window placement: winit on X11; on Wayland under KDE a KWin script loaded through `org.kde.KWin` `/Scripting` on a helper thread; false on other Wayland desktops. `sister::alive(name)` asks whether a window answers without sending it anything. A request can carry live text (2 MiB cap) or end it. Request receivers are handed folders as well as files (`mdedit <dir>`); the paths-only receivers still get files only. `docs/SISTER.md` is the protocol. | Unit tests; run on KDE Wayland with both apps: side-by-side placement and a scripted edit showing unsaved in the viewer; the KWin move (`examples/place.rs`, seen with a KWin listing script, left and right half, clamped to the panel), the message between two real processes, a spawn of a recording script. X11, GNOME, Plasma 5 not run. |
| System theme (`platform::system_is_dark`) | `org.freedesktop.appearance` `color-scheme` from the settings portal (zbus; read on a helper thread that then listens for `SettingChanged`; `platform::LastGood` keeps the last answer, and `platform::watch_system_dark(wake)` wakes on a change). The first call in the process waits up to 500 ms for the first answer, as the old blocking read did; every later call is at once. False before the first answer; after a failure the last answer stands. | The old one-shot read ran in about 1.6 ms, dark, matching `gdbus` and KDE's BreezeDark. The non-blocking path and its wake are type-checked only. |

The emoji box: a cluster flagged as emoji is looked up in the style's family list first and in the
`emoji` generic only afterwards, and the first font with the character wins. The editor's list ends
in `monospace`, which on this machine includes Adwaita Mono, whose monochrome U+1F642 is a tall
pill with a face (glyph id 7598, not `.notdef`): that is the "box". Fix in the family string: name
the colour emoji fonts before the generic (`"..., DejaVu Sans Mono, Noto Color Emoji, monospace"`);
both apps do. The viewer's `sans-serif` had the same flaw (DejaVu Sans has a monochrome U+1F600).
A second case: `❤️` and `⚠️` (a base plus U+FE0F) drew as text glyphs because a font in the style's
own list has the base character. `push_emoji_runs(&mut builder, text, &stack)` (bbb1c7a) pushes the
colour emoji families, then the style's own, for the byte ranges that are a base plus U+FE0F, a
keycap U+20E3 or a skin-tone modifier, or a ZWJ sequence of pictographs. A bare `✔`, `→` or `©` is
not touched. Looked at in shots of both apps; cost about 29 us against 20 us for a line with emoji
in the editor, none for ASCII.

## Window host backends

| Backend | Entry point | Runtime coverage for GTK integration |
|---|---|---|
| X11 | `host::run_gtk` with feature `host-gtk` and GTK3 | The `linux-host-gtk` CI job uses Xvfb and a session bus. It checks a GTK-only wake, the resulting frame on the X server, a host timer, idle UI thread activity, clean exit and the error for a Wayland-only `GDK_BACKEND`. |
| XWayland | `host::run_gtk` uses the same X11 route against XWayland | XWayland desktop runtime remains unverified. |
| Native Wayland | `host::run` uses winit's own loop | GTK embedded children are unavailable. The `linux-child-x11` CI job tests the host's fallback under headless Weston with no X11 display. |
| Any, GTK off screen | `host::run_gtk_native` with `host-gtk`: winit and GDK each on what the session offers (native Wayland where there is one) | No X11 children. For GTK content drawn off screen into a composition layer (feature `layers`, its pixel route); the `linux-child-x11` job runs a WebKitGTK page in a layer under headless Weston and under Xvfb. |

See [GTK3 and the X11 host](features/k3-host-gtk.md) for the event sources and test command.
See [Composition layers on Linux](features/j1-layers-linux.md) for a web page under the toolkit's
menus and dialogs on every session (the pixel route) and why Wayland subsurfaces were not taken.
See [X11 children in a host layout slot](features/k3-x11-child-windows.md) for WebKitGTK embedding
and the Xvfb and Weston probes.

**X errors on GTK's connection.** Xlib has one error handler per process, and winit installs its
own when its event loop opens, in place of GDK's. winit keeps the last error it is handed and
panics at its next check of a request of its own ("Failed to unfocus input context"), so an X
error raised on GTK's own connection, such as WebKitGTK's `glXDestroyWindow` on a window already
gone (GLXBadWindow), ended the host. `host::run_gtk` therefore registers, once per process and
before any GTK child exists, a winit Xlib error hook
(`winit::platform::x11::register_xlib_error_hook`, in stock winit too) that drops the errors
whose display is GDK's X11 display (`gdk_x11_display_get_xdisplay`); errors on winit's own
display still reach winit, and GDK's error traps, which install GDK's handler while they are
held, are untouched (`platform/child_window/x11/errors.rs`, the predicate unit-tested). An
application of `run_gtk` needs no hook of its own for this; one it registered itself still
works. Not reproduced here: the GLXBadWindow itself (reported by mdmail in a nested KWin with
XWayland); only the predicate is tested, and the hook is registered on every `run_gtk` run.

## What is not implemented or not verified

- Any run on Windows of this branch. The apps' Windows files were cross-compiled on Linux and
  checked under Wine only.
- Desktops: GNOME (Mutter) and other portal backends were not available; X11 (Xwayland) was run
  only for the shadow example. KDE Plasma on Wayland and sway (headless) are what ran.
- Fractional display scales in a real window, and two monitors with different scales.
- The dialogs beside a window: they have no parent window, so they are not modal to it.
- A real portal change waking the application: `system_is_dark` now listens for the portal's
  `SettingChanged` signal and `watch_system_dark(wake)` calls a wake, but that path was
  type-checked only (no Linux desktop run); the theme answer itself was read earlier.
- HiDPI scale without a window (`system_scale` is 1.0), double-click and caret-blink settings
  (fixed values), subpixel order (RGB), `reveal_in_file_manager` (runs `xdg-open` on the folder, so
  it does not select the file).
- `update-desktop-database` taking effect in a desktop session, and the apps' "Make default"
  command (it edits `mimeapps.list`; only unit-tested against a temp directory).
- An AppImage updating itself from a published release.
- Non-x86_64 Linux: the manifest only has `linux-x86_64`.

## File associations

`desktop_entry::ensure` writes `MimeType=` (semicolon-terminated) and `Exec=... %F`, then runs
`update-desktop-database <applications dir>` when that program exists (absence and failure ignored),
so the app shows under "Open with" without a logout. It takes no defaults. `make_default(name,
mime_types)` and `is_default(name, mime_types)` edit and read `[Default Applications]` in
`$XDG_CONFIG_HOME` or `~/.config` `/mimeapps.list`; the apps call them from a menu command.
`EDITOR_MIME_TYPES` and `VIEWER_MIME_TYPES` are the shared lists. Run: unit tests against a temp
directory only (and mdedit's entry and icon written to a scratch data folder); the apps' command
was not run, and `update-desktop-database` was not checked to take effect in a desktop session.
The AppImages are built in the apps' repositories (Ubuntu 20.04 container, so glibc 2.31 or later),
not here.

## AppImage self-update

A renamed image, a FUSE mount with a basename-only source, and an extract-and-run launch can
update if the running Type 2 runtime exposes enough information in `/proc`. A plain binary that
inherited the environment, an executable on a nested mount, or an installation path now naming a
different inode cannot. If a wrapper closes the AppDir handle or keepalive pipe inherited by
the application, mounted self-update is unavailable. An ancestor can hold pipes for other
AppImages, so its descriptors are not used as a fallback. Unsupported runtime layouts and
restricted `/proc` also leave self-update unavailable.

Only the application the image starts updates it: the AppDir's `AppRun`, followed to its end,
must be the file the process executes (the applications' images link `AppRun` to
`usr/bin/<name>`, which links to the executable). A second program packed in the same image, an
engine or a sister application, updates nothing. So does an image whose `AppRun` is a script
or a launcher of its own; an application built that way needs another rule before it can
update in place.

The kernel shows no link from a FUSE mount to the process that serves it, so the keepalive
pipe alone would let the live daemon of another image vouch for `$APPIMAGE` while the AppDir
is a different image's. The mount is therefore tied to the file by the filesystem itself: the
squashfs superblock is read from the image (it begins where the runtime's ELF ends, found as
the runtime finds it), and its inode count and its size in blocks must be what `statvfs`
reports for the AppDir. A 64-bit little-endian runtime with a squashfs 4 filesystem is
understood; anything else, or a mount that reports other numbers, leaves mounted self-update
unavailable. Two images agree in both numbers only when they hold the same filesystem, to
the block and the inode. This guards against an inherited or mixed-up environment; another
program of the same account can replace the image without asking, and no check here is a
defence against that. Extract-and-run needs no such tie: only the image's own waiting
runtime is the direct parent of its `AppRun`.

The folder must be writable. The updater checks identity again after download, immediately
before swapping, and before cleaning up. It never truncates an existing `.new`; if identity is
lost after staging, it leaves the staged file alone instead of trying to clean up beside an
unverified target. Downloads and hash checks finish before the install takes the lock. It is
held only while staging, swapping, and removing failed stages. The owner-private, writable
`.lck` file beside the image stays in place; it is not a lock on the image.

An exclusive `.lku` claim keeps clients with and without `flock` from working at the same time.
Where `flock` works the claim is an owner-private empty directory. The next holder of the same
advisory lock reclaims an abandoned directory, moving it aside intact if it is not empty. Hosts
using advisory locking on a share must use the same advisory lock domain for this to be safe.
Where `flock` reports `ENOLCK`, `EOPNOTSUPP`, or `ENOSYS`, the claim is a file instead; a busy lock
and other errors never take this fallback. The fallback needs hard links: it writes and flushes a
private draft, then links it to `.lku` without replacing an existing claim, so a crash cannot
leave a partially written owner record.

The record gives the machine ID, Linux boot ID, PID namespace, PID, and process start time.
A later updater or launch clean-up recovers a claim from the same machine after a reboot, or
within the same PID namespace when the recorded process is gone or its PID has been reused.
Exclusively published reclaim markers serialize reclaimers, which recheck the claim's inode
before unlinking it. A crashed reclaimer's marker can be skipped using the same owner check.
Neither an active claim nor a claim owned by another account is removed. A different machine,
an unreadable legacy record, or a legacy directory without working `flock` requires manual
recovery: remove only the named claim, after confirming no host is updating or cleaning up.

An interrupted install can replace its leftover `.new` beside the verified image only if it is
a singly linked regular file owned by the current account. The updater opens the new stage
exclusively at mode 0600, then changes it to 0755 after writing. `.new` and `.old` sit beside
the image, with no separate engine.

The swap uses device and inode numbers to check which files it moves. What the image's name
denotes is noted before the installation is verified, and the staged file stays open from its
creation. `renameat2(RENAME_EXCHANGE)` swaps `.new` and `<image>` in one step. After checking
both identities, the updater moves the previous image from `.new` to `.old`. It exchanges the
names back if the checks or retirement fail. An exchange refusal of `EINVAL`, `ENOSYS` or
`EXDEV` uses the original two renames with their identity checks and rollback. A crash between
those fallback renames can leave the image at `.old` with the installed name missing.
A failed installation removes its `.new` only while that name is still its own file.
The clean-up at a later launch takes the same update lock and claim: while an installation
holds them, nothing is removed. It makes no lock file when there is nothing to remove.
An owned, regular `.old` with multiple hard links can be unlinked at clean-up or during the
next update: the other names for the old image are unchanged, and the account owning the
file need not be the only one with a name for it. `.new` still has to be singly linked.
Neither path follows a symlink or removes a folder or a file owned by another account.

These tests are Linux-only: type-checked from Windows and run by CI on Linux, not on a
desktop. One real run was made on 2026-11-27 (Debian 13 x86_64 VM; an image built with
appimagetool continuous build 370, Type 2 runtime, squashfs 4, laid out like mdview's `AppRun`,
`usr/bin`, `../lib`):

- A mounted launch was accepted for self-update, and the squashfs geometry matched `fstatvfs`
  exactly (3 blocks, 10 inodes on both sides). `--appimage-extract-and-run` was accepted, and so
  was a renamed copy.
- The inner binary run directly with `APPIMAGE` set (also with `APPDIR` set, and inside a live
  `--appimage-mount`) was refused.
- A full local install, mounted and extract-and-run: the new image was swapped in, `.old` kept
  and `.lck` (0 bytes, 0600) left. The next launch removed `.old` and kept `.lck`. A stale `.new`
  of the account was removed and a `.old` symlink left alone.
- The single-instance hand-over between two processes of the same image was delivered.

Not covered: the real mdview and mdedit images (built in an Ubuntu 20.04 container), an update
downloaded from a published release, a real share without `flock`, and a launch from a desktop
entry. The hard-link, simulated lock-error, recovery, and download-scope tests run only on Linux.

## Window shadow (`mdshared_ui::shadow`)

An undecorated window gets no shadow from the compositor on Linux. `Shadow::attach(&window)` is
the one entry point and picks a route (`MD_SHADOW=client|kwin|none` forces one,
`MDSHARED_NO_SHADOW=1` turns it off):

| Route | Where | How | The app paints? |
|---|---|---|---|
| **client** (Wayland) | every compositor, with the patched winit | the window is the inner rectangle of a larger transparent surface (`xdg_surface.set_window_geometry`), the shadow lives in the margin | yes, `Shadow::paint_frame` |
| **client-x11** | X11 and Xwayland, feature on | ARGB window plus `_GTK_FRAME_EXTENTS` and an input shape (x11rb, a second connection; no winit change) | yes, same call |
| **kwin** | KDE Wayland | KWin's `org_kde_kwin_shadow_manager`: eight tiles handed over once (about 21 KB, 36 px reach, sigma 12, dropped 6 px; peak alpha 0.35, 0.20 inactive) | no |
| none | anything else | `attach` returns `None` | |

**Policy (`Mode::Auto`, `shadow::decide`, a tested table).** On Wayland where the compositor offers
KWin's shadow protocol (KDE) Auto uses it and the window is created exactly as without a shadow:
not transparent, no margin, no size growth. The client margin is used only where the protocol is
missing (GNOME, sway, other compositors) and the feature is built. On X11 Auto gives no shadow
(the window manager may neither place the window by its margin nor composite it); the window
host makes one exception, for a window with native children (see "In a window of the host").
`MD_SHADOW=client|kwin|none` force a route wherever it can work (`client` also on X11 and on KDE).
`Shadow::prepare` runs before the window exists, so it asks the event loop's display whether the
protocol is there (one registry round trip on a private queue, cached for `attach`): measured
0.07 to 0.5 ms (first call in a process; 0.07-0.09 ms typical), release build, KDE. The client
routes exist only with the cargo feature `client-margin`; without it the crate builds against
stock winit and Auto is KWin-or-nothing, as before.

### Why a patched winit (and softbuffer)

winit creates the `xdg_surface` privately and itself calls `set_window_geometry(0, 0, w, h)` on
every resize, so an app cannot say "my window is an inner rectangle of the surface". The fork
`github.com/Kaan88/winit`, branch `md-0.30.13` (version still 0.30.13; see `PATCH.md` there) adds
`WindowExtWayland::set_content_margin(u32)` and `content_margin_now() -> u32`. Behaviour is
unchanged unless `set_content_margin` is called with a margin above 0, and nothing happens while
winit's own client-side frame (sctk-adwaita) is shown.

softbuffer 0.4.8 on Wayland always creates its buffers as `wl_shm` XRGB8888: the alpha byte is
ignored, so the margin comes out opaque black (run: `MD_ALPHA=0` in the example shows exactly
that). softbuffer's unreleased master has `AlphaMode`, but a different API (`Pixel`,
`buffer.pixels()`), so the apps would have to be ported; the small patch
`docs/patches/softbuffer-0.4.8-wayland-alpha.patch` (about 55 changed lines in 5 files) adds
`Surface::set_premultiplied_alpha(bool)` instead (Wayland: ARGB8888 buffers; everywhere else a
no-op returning false; X11 with an ARGB window already honours alpha). It is published as
`github.com/Kaan88/softbuffer`, branch `md-0.4.8`, rev `dd18fec9d08e2f466c42d4c2cece62aa0ee1eba9`
(the patch on the v0.4.8 tag, crate version unchanged).

Both apps pin winit `89ace86e65387b44cec55730e5691e894b451722` and softbuffer
`dd18fec9d08e2f466c42d4c2cece62aa0ee1eba9` this way.

### Enabling it in an app

In the app's workspace root, next to the other overrides:

```toml
[patch.crates-io]
winit = { git = "https://github.com/Kaan88/winit", rev = "<sha of md-0.30.13>" }
softbuffer = { git = "https://github.com/Kaan88/softbuffer", rev = "dd18fec9d08e2f466c42d4c2cece62aa0ee1eba9" }
```

and in the app's `Cargo.toml`: `mdshared-ui = { ..., features = ["client-margin"] }`. Both
together: the feature calls winit functions that stock winit does not have. A build without the
patches leaves the feature and the `[patch]` out; the same source then falls back to KWin.

### The app-side checklist

1. **Transparent window.** `Shadow::prepare(attributes, Mode::from_env(), event_loop)`: sets
   `with_transparent(true)` when a client route may be used and, on Wayland, grows a logical
   `with_inner_size` (the CONTENT size you want) by the margin, because there the initial size is
   a surface size. On X11 it does not grow it (the window manager takes the whole X window for
   the surface, so the content opens `2 * EXTENT` logical px smaller than asked): grow it
   yourself there. The window host does (below). Do not pass a min size through the
   attributes; see 7.
2. **Attach** once after `create_window`: `let mut shadow = Shadow::attach_mode(&window, mode);`;
   keep it for the window's life. Then, if `shadow.wants_alpha()`:
   `surface.set_premultiplied_alpha(true)` on the softbuffer surface (patched softbuffer), and
   write **content pixels with alpha 0xFF** (a `0x00RRGGBB` pixel is transparent from then on: an
   invisible window if you forget).
3. **Two sizes.** `window.inner_size()` and `WindowEvent::Resized` report the SURFACE: allocate
   the softbuffer buffer from them. The content is `shadow.content_size(sw, sh)` (surface minus
   `2 * margin`, device px): render the content at that size into its own bitmap and copy it to
   `shadow.content_origin()` (`(margin, margin)`) in the buffer, row by row. `shadow.margin()` is
   0 while maximized, fullscreen or tiled: the content is the whole surface then and nothing is
   painted. `surface_size` is the inverse of `content_size`.
4. **Keep the shadow in step.** On `Resized`, `ScaleFactorChanged` and `Focused` call
   `shadow.update(&window, scale, active)`; it re-reads the margin in force from winit (a
   maximize, restore or tile arrives as a `Resized`) and returns true when what you draw
   changed: redraw then.
5. **Paint** in the redraw, after the content copy: `shadow.paint_frame(&mut buffer, sw, sh,
   buffer.age())`. It fills only the margin and touches no content pixel. The margin does not
   change between frames at one size, so a normal frame writes none of it: softbuffer keeps two
   buffers and resizes each lazily, so after a change of size, margin, scale or focus both are
   repainted once (two frames); a buffer of age 0 is repainted at once. Cost, release build,
   scale 1: `paint` 10 us at 672x472 and 45 us at 3440x1440 (1.35 MB written), 113 us at 3840x2160
   scale 2; `Painter::new` (tiles, on a scale or focus change) 0.14 ms; `paint_frame` on a normal
   frame is a comparison. With `present_with_damage`: the margin needs no rectangle on a normal
   frame; on the two repaint frames damage the whole surface (a buffer after a resize is new
   memory).
6. **Pointer.** `CursorMoved` is in surface coordinates: `shadow.to_content(x, y)` gives content
   coordinates for hit-testing (`to_surface` goes back). In the resize band they are negative or
   past the content size: the compositor delivers events only from the content grown by
   `RESIZE_BAND` (6 logical px, the winit patch's input region) and lets clicks in the rest of the
   shadow through to the window behind. An edge hit test written as `x < edge` (not `0 <= x <
   edge`) therefore catches the outer band too and `drag_resize_window` keeps working; an app that
   resizes only from inside its content needs no change. `shadow.takes_input(x, y, sw, sh)` is the
   same rule for tests. X11: the same, by an input shape.
7. **Minimum size.** The winit patch counts min/max sizes as CONTENT sizes on Wayland, so
   `with_min_inner_size(520x360)` keeps its meaning there. On X11 the window manager sees the whole
   window: call `shadow.set_min_content_size(&window, size)` after `attach` on every route (it adds
   the margin on X11 only) instead of the attribute.
8. **Sizes you request** (`request_inner_size`) are surface sizes on Wayland: add `2 * margin /
   scale` logical px. winit on Wayland applies such a request at once and sends no `Resized` for
   it: read `inner_size` again at the next redraw (the window host does, see below).

### In a window of the host (`mdshared_ui::host`, feature `host-shadow`)

The window host does every step above itself (`host/margin.rs`); the application changes no
code. What it turns on:

| Wanted | In the application's `Cargo.toml` | Result |
|---|---|---|
| KDE shadow only | `mdshared-ui = { ..., features = ["host-shadow"] }` | KWin's protocol on KDE Wayland, square corners; nothing on other desktops or X11 |
| Shadow and rounded corners everywhere on Wayland | `features = ["host-shadow", "client-margin"]` and the two `[patch.crates-io]` lines of "Enabling it in an app" in the workspace root | the client margin with the corners of `Config::corners` (default round), on KDE too; `Config::corners(Corners::Square)` keeps KWin's protocol on KDE |

The `[patch]` is required with `client-margin`: the feature calls `set_content_margin` (winit fork)
and `set_premultiplied_alpha` (softbuffer fork), which stock crates lack, so a build without the
patches fails to compile rather than run without a shadow. Without `host-shadow` the host opens
its window exactly as before.

What the host does: `Shadow::prepare_corners(attrs, mode, config.corners)` before
`create_window`, `attach_corners` after it, `set_min_content_size` with `Config::min_size`,
`update` on `Resized`, `ScaleFactorChanged` and `Focused` (everything is redrawn when it says so),
`set_premultiplied_alpha(wants_alpha())` on the surface; each present sizes the buffer to the
surface, copies the content to the margin's offset with alpha 0xFF, calls `paint_frame` with the
buffer's age (the whole surface is damaged when it painted) and `paint_corners` with the
rectangles copied. The host's bitmap, damage, pointer, resize band, `Event::Resize`,
`Cx::size`, the accessibility bounds and the input method's caret are all content coordinates:
the pointer is moved back by the margin (the host's `Inset::pointer`, which is `to_content` then
logical px), the caret area out by it, and a pointer on
the margin outside the resize band is ignored unless a button is held (moving onto it is a
`PointerLeave`, and the release of a press ignored there is ignored too). Only what winit
hands over directly stays in surface coordinates: `App::raw`'s events and `Cx::window()` (and so
does an X11 window the application puts in the host's window itself, not through
`Cx::place_child`). `mode` is `Mode::from_env()` (`MD_SHADOW`), except for a window with
`Config::native_children` (`host_mode` in `host/margin.rs`, a tested table). The X11 rows hold
for a `host::run_gtk` window, the only one whose X11 children the host offsets; any other window
with native children takes the Wayland row's answer (KWin's route, nothing on X11), as before:

| Native children, session | `MD_SHADOW` unset (Auto) | `client` | `kwin` |
|---|---|---|---|
| Wayland | KWin's route only (children are not embedded there) | KWin's | KWin's |
| X11 or XWayland, the window manager lists `_GTK_FRAME_EXTENTS` in `_NET_SUPPORTED` and a compositor owns `_NET_WM_CM_S<n>` | the client margin, `client-x11` | `client-x11` | none |
| X11, either missing (no compositor: the margin would be black) | none | `client-x11` (forced) | none |

The host's first window is `Config::size` of content on both client routes: `HostShadow::prepare`
grows the logical size by the margin on Wayland (through `Shadow::prepare_corners`) and on X11
(`client-x11`, which `prepare_corners` leaves alone), with `shadow::grown_by_margin`; at scales
where `36 * scale` is whole the content is exactly `Config::size` in device px (a unit test checks
1 to 2). Before 2026-12-09 the X11 content opened 72 logical px smaller each way. A size restored
later with `place::set` is the surface's and is not grown. An application converting surface
coordinates reads the margin as `Cx::margin()` (logical px; exact device px after `* scale` and
rounding) and the content's place on the desktop as `Cx::content_rect()` (physical px, `None` on
Wayland); the margin is `HostShadow::inset`'s, so on X11 it stays while maximized, tiled or
fullscreen.

The two X11 answers are asked once, before the window is made, on a connection of their own (five
round trips), and only for a `host::run_gtk` window with native children. The route is fixed when the window is
made (its ARGB visual is chosen then): if compositing stops afterwards, as when KWin's compositing
is suspended on an X11 session (Alt+Shift+F12) or the compositor quits, the margin turns black
until compositing resumes. This holds for `MD_SHADOW=client` too; it cannot happen under XWayland. On `client-x11` the host places the
children of `host::run_gtk` (`Cx::register_x11_child`) past the margin: before each frame's plan
it hands their backend the margin, the content's size and the corner radius, a shown child is
configured `m` px further in, a parked one stays at `(-w, -h)` (off the surface), and every child
gets an X Shape bounding region that cuts it to the content's rounded rectangle (`child_clip`), so
a child reaching past the content draws on neither the shadow nor a cut corner. When the margin,
the content's size or the radius changes, every child is placed again. A container made by
`Cx::create_x11_child_container` under the 32-bit (ARGB) window takes the screen's own visual and
depth (24 bits), with the default colormap and a white background, so a web view inside is opaque.
`Cx::show_native_context_menu` moves its anchor by the margin and keeps it on the content. Focus
hand-back works on window ids and the input method's area already adds the margin, so neither
changed. `MDSHARED_NO_SHADOW=1` turns it off; `MDSHARED_SHADOW_LOG=1` prints the route taken
(`"client"`, `"client-x11"`, `"kwin"` or `""`).

On X11 the margin stays in force when the window is maximized, tiled or fullscreen, so the
children never move: the corners are then square, the margin is cleared to transparent (it lies
over the next monitor or a neighbouring tile), and the input shape is the content alone, with no
resize band. Tiled is read from the window's `_NET_WM_STATE` (maximized one way only) and from
`_GTK_EDGE_CONSTRAINTS` (any edge tiled, Mutter's way). This holds for every `client-x11` window,
`MD_SHADOW=client` ones included.

A size the application asks for with `Cx::window().request_inner_size` is the surface's
(checklist item 8): add the margin in force, the surface's `inner_size` less `Cx::size` at the
scale. winit on Wayland applies the request at once without a `Resized`; the host notices the
new surface size at the next redraw and gives `Event::Resize` before drawing, on every route
(before, the application kept drawing its old rectangle and the rest of the window was black).
Run 2026-12-09, headless in `kwin_wayland --virtual`: Sözlük switching between its 420x660 and
1120x740 views on the `client`, `kwin` and no-shadow routes, before and after (screenshots
taken inside the nested KWin); not run on the real desktop, X11 or a fractional scale.

Run 2026-12-09 on this machine (CachyOS), headless, the probe of
`examples/webview_child_x11` built from `examples/webview_child_x11_margin` (`host-gtk`,
`host-shadow`, `client-margin` and the two patches) with `--margin`: under `xvfb-run` with
`MD_SHADOW=client` at scales 1 and 2, route `client-x11` (margin 36 and 72 px), each shown
container at its slot's device rectangle plus `(m, m)`, a parked one at `(-w, -h)`, a child past
the bottom-right corner shaped so the corner pixel and everything outside the content are cut
while the page shows inside, the shape gone when it is back inside, 24-bit containers under the
32-bit window, the menu at its anchor in the content, and every focus, key, menu and parking step
of the probe as without the margin. Inside `kwin_wayland --virtual --xwayland` on a session bus of
its own, with no `MD_SHADOW`: route `client-x11` (KWin lists `_GTK_FRAME_EXTENTS` and composites)
and the containers at slot plus 36 px; the probe's pixel reads do not work on rootless Xwayland,
so the rest was not run there. Not run: the real KDE desktop, GNOME, a compositing X11 desktop,
sway's XWayland; KWin's and Mutter's quick tiling (whether they set the tiled atoms read here);
a click through the cleared margin of a tiled window. Not seen by a person.

Run 2026-12-08 on this machine (CachyOS), headless: `examples/host --cycle` inside
`kwin_wayland --virtual` on a session bus of its own, with `MDSHARED_SHADOW_LOG=1`. Stock crates
and `host-shadow`: route `kwin`, content 720x420, maximize 1280x800, restore 720x420, no failed
present. `host-shadow,client-margin` with the two patches: route `client`, the same content sizes
(the surface 72 px larger each way while restored), maximize with no margin, no failed present.
Not seen by a person (no screenshot of the nested compositor was taken), and not run on the real
desktop, GNOME, sway, X11 or at a fractional scale.

The shadow's logical reach is 36 px (`EXTENT`); the margin in device px is `ceil(36 * scale)`. At
fractional scales it is whole for 1.25, 1.5 and 1.75 (45, 54, 63); at others the content edge
falls between device pixels and blurs by under half a pixel.

## Rounded window corners (`mdshared_ui::corners`, `shadow::Frame`)

Both apps offer a "Window corners" setting (Square, Small = 4, Round = 8 logical px, default
Round; the radius scales with the display). Per platform:

| Where | How |
|---|---|
| Windows 11 | `corners::set_window_corners(hwnd, c)`: `DWMWA_WINDOW_CORNER_PREFERENCE` (do not round, small, round). DWM draws it and squares a maximized window itself. Windows 10 does not know the attribute: the call fails and is ignored. |
| Wayland, client margin | The content's four corner squares are cut with an anti-aliased mask in the ARGB buffer (`Shadow::paint_corners`); the shadow beneath them is drawn for the window's own rounded shape. Square while maximized, tiled or fullscreen (margin 0). |
| KDE Wayland | KWin's shadow route leaves the window opaque, so with rounded corners wanted `Auto` takes the client margin on KDE too (`decide(.., round)`); with Square it keeps KWin's protocol. Switching on from Square at run time on KDE has nothing to draw on until the next start. |
| X11 | No margin by default, so the window is opaque and stays square. With `MD_SHADOW=client` (ARGB window; not for a `host::run` window with native children, which keeps KWin's route), or a `host::run_gtk` window with native children on a compositing window manager that honours `_GTK_FRAME_EXTENTS`, it rounds like Wayland, and squares while maximized, tiled or fullscreen (tiling read from `_NET_WM_STATE` and `_GTK_EDGE_CONSTRAINTS`), its margin then cleared to transparent. |

Cost: the mask touches only the four corner squares (`4 * r^2` pixels, 256 at scale 1), and only
in a frame that copied content into them (`paint_corners` takes the damage rectangles; it rebuilds
the squares from the app's bitmap, so a corner that was not copied again keeps its cut). Nothing
runs per frame when the corners are square or when the window is maximized. The shadow's margin
tiles are unchanged: the blurred shadow of a rounded rectangle differs from the plain one by about
one alpha step for these radii, so only the shadow beneath the uncovered pixels is added
(`r * r` values per top and bottom corner, computed once with the tiles). `Frame::preview` composes
the same pixels over a flat backdrop for the apps' `--shot` pictures.

### What was run (2026-11-14, this machine: KDE Plasma 6 Wayland, 3440x1440, scale 1; cargo 1.99)

`examples/shadow.rs` models the apps (content bitmap rendered separately, copied to the margin
offset; `drag_resize_window` from the content edges, `drag_window` from a fake 40 px title row).
`MD_SHADOW=client|kwin|none`; arguments `backdrop`, `backdrop-dark`, `maximize`.

- softbuffer: stock 0.4.8 gives an opaque black margin; with the alpha patch the margin is
  transparent and the shadow shows. Screenshots over a light and a dark backdrop: the content
  pixels (corner marks, 1 px border, title row) are exactly what was rendered and the shadow is
  pixel-identical to the KWin route's.
- KWin's `frameGeometry` read from a KWin script: normal 600x400 (the content; surface 672x472);
  maximized 3440x1396 (surface 3440x1396, margin 0, content flush to the screen edges); restored
  600x400 with the shadow back; quick-tiled left 1720x1396 (surface 1720x1396, margin 0, content
  edge on the screen edge and flush on the split line).
- X11 (Xwayland, `WAYLAND_DISPLAY` unset): ARGB window, `_GTK_FRAME_EXTENTS` honoured by KWin:
  `frameGeometry` 600x400 normal, 3440x1396 maximized, 1720x1396 tiled; the shadow shows. On X11
  the margin stays in force when maximized (it lies off screen) and when tiled (the shadow was then
  drawn over the neighbouring tile: winit's X11 window does not report tiling; GTK sets the
  extents to 0 on maximize and tile for this reason). Since 2026-12-09 the shadow reads tiling
  from the window's atoms and clears the margin instead, keeping the extents so a host's X11
  children do not move (see "In a window of the host"); that was run headless only, and the
  quick-tile atoms KWin sets were not checked.
- A wlroots compositor: sway in a container (`WLR_BACKENDS=headless`, no display access): the
  client route works, window geometry honoured (`swaymsg` rect = content), fullscreen margin 0,
  scale 2 correct. Not run: Mutter/GNOME (not available), a click through the margin and
  `drag_resize_window` from the outer band (need input), fractional scales on a real compositor.

GNOME (Mutter) and wlroots compositors have no KWin shadow protocol, so the kwin route returns
`None` there; they use the client route when the patches are in. The KWin shadow object is leaked,
not destroyed, when `Shadow` is dropped: the app's state is usually dropped after the event loop,
when the `wl_display` is gone, and a request then crashes. The compositor removes it with the
surface.

## Window backdrop (`mdshared_ui::blur`)

Added on `f/linux-frost`. **Compiled for Linux only (the module checked in isolation against the
same winit and wayland crate versions, with clippy `-D warnings`); never run or seen on Linux.**

On Windows the "Window backdrop" setting is DWM's Mica or Acrylic behind a chrome made of
transparent pixels (`frost`). On KDE Plasma under Wayland the same chrome logic is used and the
compositor is asked to blur behind the window instead:

- `blur::available(&Window) -> bool`: a Wayland window on a compositor that offers
  `org_kde_kwin_blur_manager`. One registry round trip on a private queue over winit's
  `wl_display` (the way `shadow/wl.rs` does it), kept per window. False on Windows, X11, GNOME,
  wlroots and with `MDSHARED_NO_BLUR` set.
- `blur::set(&Window, on) -> bool`: `manager.create(surface)`, `set_region(None)` (the whole
  surface), `commit`; off is `manager.unset(surface)` and `release`. False when there is no
  protocol (nothing done). Turning it on also calls `Window::set_transparent(true)` (the surface
  then declares no opaque region) and requests a redraw, because the compositor applies the blur
  with the surface's next commit. State is a thread-local map keyed by the `wl_surface` pointer;
  entries are leaked on purpose, as the shadow's are (the apps drop state after the `wl_display`
  is gone). No new crates: `wayland-protocols-plasma` already had the `blur` module; Cargo.lock
  is unchanged.
- `frost::BlurSystem(&Window)`: the `frost::System` that calls the two above. `Frost::sync` is
  unchanged: it asks `available()` when the setting changes and when the window gets focus, and
  frosts the chrome (keys the flat colour out) only while focused and the compositor took the
  request.
- `Frost::wants_alpha()`: true while the chrome is frosted.

### Can the pixels carry alpha on Wayland? Only in part, and the apps must opt in

Blur behind an opaque surface shows nothing, so three things are needed:

1. The surface must not declare an opaque region: winit's `with_transparent(true)` at creation, or
   `Window::set_transparent(true)` later. `blur::set` does the latter, so this needs nothing from
   the app. (It is never switched back off: winit has no getter for the creation-time value, and
   the shadow's client route needs it.)
2. The buffers must be ARGB8888. softbuffer 0.4.8 on Wayland makes XRGB8888 buffers and ignores the
   alpha byte; `docs/patches/softbuffer-0.4.8-wayland-alpha.patch` adds
   `Surface::set_premultiplied_alpha(bool)`. **The window's softbuffer surface belongs to the
   app, so the shared code cannot do this**: the app must call
   `surface.set_premultiplied_alpha(frost.wants_alpha() || shadow.wants_alpha())`. The apps that
   already use the shadow's client route call it with `shadow.wants_alpha()`; KDE with the KWin
   shadow route does not, so there the frost needs the new call.
3. The frame written with alpha: marked chrome pixels through `frost::key_out`, premultiplied
   (which ARGB8888 on Wayland expects), everything else alpha `0xFF`. This is what the Windows
   copy already does; the app's non-Windows copy path must do the same while `frost.key()` is
   `Some`.

Without 2 and 3 the blur is requested and nothing shows; the apps do not have 2 for the frost
today. Apps also pass `&mut frost::BlurSystem(&window)` to `Frost::sync` off Windows.

Known limits: Mica and Acrylic are both just the blur (the veil of Acrylic, 150, is still
applied, Mica has none, so Mica over a bright window can lose contrast); the blur follows the focus
rule of the Windows code (flat while the window is unfocused); a window destroyed and a new one given
the same `wl_surface` address would find a stale entry (not seen: apps keep their windows); the
setting's row is not hidden by the shared code where `available()` is false.

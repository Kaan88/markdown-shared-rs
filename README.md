# markdown-shared-rs

The code that [markdown-viewer-rs](https://github.com/Kaan88/markdown-viewer-rs) (`mdview`) and
[markdown-editor-rs](https://github.com/Kaan88/markdown-editor-rs) (`mdedit`) both use: the
hand-drawn window chrome, the painter, the text engine and syntax highlighting. It is growing
into the toolkit for further applications (a mixer panel, a music player, a file manager, a
terminal): widgets, list models, animation and a terminal emulator's model.

**Building an app, or porting one?** Start with [docs/PORTING.md](docs/PORTING.md) (the host or
a loop of your own, the dependency lines and features, the rules every application keeps,
what to use when) and the example
[`app_skeleton`](crates/mdshared-ui/examples/app_skeleton.rs), then
[I want to ...](docs/CATALOGUE.md#i-want-to-) for each piece. **Moving your pin?** Read
[docs/CHANGES.md](docs/CHANGES.md): what changed for applications since your commit.
For Markdown page rendering and other reusable sibling crates, see
[What exists outside these crates](docs/CATALOGUE.md#what-exists-outside-these-crates).

**Working here?** Read [AGENTS.md](AGENTS.md) (rules, build and test commands), then
[docs/CATALOGUE.md](docs/CATALOGUE.md) (every module and its entry points),
[docs/NEW-MODULE.md](docs/NEW-MODULE.md) (the checklist for adding one) and
[docs/ROADMAP.md](docs/ROADMAP.md) (what is open).

**Status: in use by both applications since 2026-11-12.** Six crates:

| Crate | Holds |
|---|---|
| `mdshared-text` | `Bitmap`, `TextEngine`, the shared font context |
| `mdshared-highlight` | syntect set-up and themes, whole-block highlighting, an incremental line highlighter, and hand-written scanners for Kotlin, Swift, PowerShell, Dockerfile, Vue and Svelte and others (no vendored grammars: all code is original and MIT, nothing third-party was copied) |
| `mdshared-ui` | `Painter`, palettes, menu, text field, folder tree, key parser, `platform`, and the generic widgets: tabs, caption buttons, scrollbar, pane pieces, tooltips and toasts, dialog frame, resize bands, the bar that offers an update, the command palette and the settings form, sliders and progress marks, table columns, splitters, the list, grid and selection models, the command table with user keys, window placement, the window shadow, animation ([docs/ANIMATION.md](docs/ANIMATION.md)), and off Windows the file dialogs, window identity and the AppImage's desktop entry |
| `mdshared-app` | Path helpers, file reading, recent files, the settings file layer, starting at sign-in (`autostart`), single-instance hand-over (a loopback port, a named mutex on Windows, a Unix socket in `single_local`), file watching, a worker thread and a worker pool, fuzzy matching, the texts of sizes, counts, times and dates (`fmt`), the hand-off between the two apps (`sister`), and updating in place: the release manifest, SHA-256, the file swap and the state behind the update bar (`updater::App` names the application; on Linux only an AppImage updates itself) |
| `mdshared-fetch` | Downloads over WinHTTP (the system libcurl off Windows) with strict limits: the image fetcher with its disk cache, and `fetch_file` for an update. No dependency on the other crates |
| `mdshared-term` | The model of a terminal emulator: a VT parser, the screen (cells, colours, scrollback, alternate screen, modes), cell selection, and keys and mouse events as bytes. No window, no process, none of the other crates; `unicode-width` for the width of a character |
| `mdshared-pty` | A pseudo-terminal: a program started with a terminal of its own (ConPTY on Windows, `openpty` on Unix), its output as bytes, its input, resize and exit status, on threads with one wake. The system side of a terminal; depends on none of the other crates |

**Linux.** Branch `feat/linux` (at `7cd6461` for mdedit 0.5.0 and mdview 0.3.0; to become `main`)
makes the crates work off Windows: downloads through the system libcurl loaded at run time, file
dialogs, self-update of an AppImage, a desktop entry with file associations (it takes no
defaults), fonts and colour emoji, the clipboard, built-in icons, the system theme from the
settings portal, window placement, the window shadow, and the hand-off between the apps. What was
run and what was not (no Windows run, KDE Plasma and sway only) is in
[docs/LINUX.md](docs/LINUX.md); the hand-off protocol is in [docs/SISTER.md](docs/SISTER.md).
`mdshared-ui`'s `client-margin` feature needs patched forks of winit and softbuffer, set through
`[patch.crates-io]` in the app (LINUX.md, "Window shadow").

Each application pins a commit of this repository in its `Cargo.toml`. The move was checked by
rendering 43 states of the viewer before and after and comparing the files byte for byte.
The window loop itself is not shared yet: each application has its own (step 4 of
[docs/PLAN.md](docs/PLAN.md)). An opt-in host, `mdshared_ui::host` (feature
`host`), with one window or several, is there for the applications that come next. Licence: [MIT](LICENSE).

This repository exists so the editor never copies code out of the viewer, and so the viewer's
size, memory and launch time are not touched by anything the editor needs.

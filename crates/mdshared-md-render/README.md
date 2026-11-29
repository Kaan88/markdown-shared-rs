# Show a Markdown page

These crates are the headless page renderer from `markdown-viewer-rs` at `01f67b2`.
Use `mdshared_md_core::parse` (or `parse_bytes`) to get a `Document`, then pass it to
`mdshared_md_render::render` for a bitmap, or keep a `DocumentRenderer` for a scrollable
view. The application owns the window, input, filesystem choices, remote image fetching,
and opening links. `export_html` makes a standalone HTML page.

| Package | Use it for |
|---|---|
| `mdshared-md-core` | Parsing, model, links, find, task boxes and rich selection |
| `mdshared-md-render` | Page layout, CPU drawing, image decoding and HTML export |
| `mdshared-md-engine-proto` | The versionless wire format used by the renderer and the engine |
| `mdshared-md-engine` | The separate rasterizer for SVG, TeX and Mermaid; its binary is still `mdview-engine` |
| `mdshared-md-preview` | The `MDVPREVIEW7` protocol; enable `server` for `Server`, `serve` and `serve_stdio` |

Existing callers can keep import names by aliasing the packages in their own manifests:

```toml
[dependencies]
mdview-core = { package = "mdshared-md-core", git = "https://github.com/Kaan88/markdown-shared-rs", rev = "<toolkit commit>" }
mdview-render = { package = "mdshared-md-render", git = "https://github.com/Kaan88/markdown-shared-rs", rev = "<toolkit commit>", optional = true }
mdview-preview = { package = "mdshared-md-preview", git = "https://github.com/Kaan88/markdown-shared-rs", rev = "<toolkit commit>" }

[features]
embedded-preview = ["mdview-preview/server", "dep:mdview-render"]
```

Preview defaults are empty; a protocol-only client needs no parser or renderer.
Core uses `mdshared-app` with defaults off, for `notes`, `wikilink` and their `files` and
`paths` helpers. That adds no third-party dependencies through `mdshared-app`. If the same
build also uses `mdshared-ui` or directly requests `mdshared-app`'s defaults, Cargo unifies
features and the full application plumbing still builds.

## Ship the engine

A third app must build or ship `mdview-engine` itself. The renderer and preview server do
not build it as a dependency. Add `mdshared-md-engine` to your build dependencies at the
same revision and explicitly build and bundle its binary; a regular Cargo library
dependency does not build the binary. From the toolkit checkout, run
`cargo build --release -p mdshared-md-engine --bin mdview-engine`; or install it with:

```sh
cargo install --git https://github.com/Kaan88/markdown-shared-rs --rev <rev> mdshared-md-engine --bin mdview-engine
```

Replace `<rev>` with your renderer's toolkit revision. Without the engine, SVG, TeX and
Mermaid show as placeholders; the rest of the page still renders.

The engine protocol has no version handshake, and every app shares the same binary name
and `MDV_ENGINE` environment variable. Ship the matching `mdview-engine`
(`mdview-engine.exe` on Windows) next to your own executable rather than relying on a
shared installation. If you need to override an inherited `MDV_ENGINE`, call
`set_engine_path` with the bundled path. The renderer looks in this order:

1. The absolute path passed to `mdshared_md_render::set_engine_path`.
2. The absolute path in the `MDV_ENGINE` environment variable, in a debug build, or in a
   release build that called `mdshared_md_render::allow_engine_env` (a program started by a
   parent that sets the variable for it, as mdedit starts `mdview --preview-server`). A release
   build that did not call it ignores the variable.
3. A sibling of the running executable.

An invalid explicit path does not fall back. Debug builds and Cargo examples follow the
same rules: if the engine is not a sibling of the example, set `MDV_ENGINE` to its absolute
path (a debug build reads it; a `--release` example does not unless it allows it). `cargo test --workspace` builds the engine for the workspace tests. Renderer unit
tests may search parent directories; engine-dependent integration tests set the engine's
absolute path from the Cargo profile directory. If testing only the renderer, build the
engine first in that target directory and profile.

Each engine limits its own memory to 1 GiB (a job object on Windows, `RLIMIT_DATA` on
Linux; macOS accepts the setting but it bounds nothing there). A job beyond it is a
placeholder. `set_engine_memory_limit(bytes)` changes the limit for engines started after the
call. An engine older than this ignores the argument and runs without a limit. When the limit is
not in force the engine writes a line to its stderr, which the renderer discards: an application
cannot ask whether the limit holds.

The ignored deadline test (`a_stalled_engine_is_killed_and_the_next_job_starts_fresh`) needs an
engine built with the `test-hooks` feature (`cargo build --release -p mdshared-md-engine
--features test-hooks`), which hangs every job when `MDV_ENGINE_STALL` is set. Never ship that
build; a plain build has no such hook.

## Release settings

Profiles belong in the application's workspace root. The source app used the following
settings; the package name in the override, unlike the executable name, changes with the move.
The original key was `[profile.release.package.mdview-engine]`.

```toml
[profile.release]
opt-level = 3
lto = "fat"
codegen-units = 1
strip = "symbols"
panic = "unwind"

[profile.release.package.mdshared-md-engine]
opt-level = "s"
```

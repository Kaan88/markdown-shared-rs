# Wrapped tooltips (`mdshared-ui::overlay`)

Use `Bubble::tip_wrapped(p, text, anchor, win_w, win_h, max_width)` for a tooltip that needs
more than one line. The width limit includes padding. The frame stays 8 logical px inside the
window, below the anchor if it fits and above it otherwise. If neither side fits, the frame
slides inside the window; an unusually tall paragraph is clipped to the available space.
The painter's existing `Wrap::Anywhere` keeps a word whole if it fits on its own line and
otherwise breaks it between shaped clusters. Layout is limited to 16 KiB of UTF-8 text to
stay below the shaper's style index limit. The measured line count picks the drawing path:
vertical tab, form feed and the Unicode next-line control are first made into newlines for
wrapped tips only. The paragraph can draw into the padding, so glyphs with ink left of the
text column are visible, but is clipped just inside the border. A non-finite anchor,
non-finite or negative width limit, or window beyond `layout::MAX_LENGTH` in logical or
device pixels gives an empty tip with empty drawing and damage bounds.

The returned `WrappedTip` exposes `rect`, `bounds`, `presence_bounds`, `draw` and
`draw_presence`. Its text, frame and shadow fade together, in place. A line that fits uses
`Bubble::tip`'s drawing and keeps its placement unless it would lose the 8 px margin. Existing
`Bubble` literals, `Kind` matches, and `tooltip::Tooltip` timing do not change.

`cargo test -p mdshared-ui wrapped_tip_specimen -- --ignored` writes both placements in light
and dark at scales 1 and 1.5 under `target/specimen/`. The host example also has `--wrapped-tip`
and `--dark` options.

Verified on Windows with CI's Rust 1.99.1: all ten repository checks, `cargo test -j 4`, the
catalogue check, and a two-second Windows host smoke run. All ten new regression tests failed
with their respective fixes temporarily reverted. The four specimen PNGs were inspected; the
host smoke run did not hover the button. No Linux or macOS run, and no human visual sign-off.
The default Rust 1.100 toolchain still reports a pre-existing Clippy warning in
`sections_tests.rs` and uses a test executable path that the updater's Cargo-build test
does not recognize.

After the tip review, all ten repository checks passed again on Windows with Rust 1.99.1,
along with `cargo test -j 4` (2,593 passed), the catalogue check and the host smoke run
without hovering. All seven new regressions failed with their fixes reverted; the tall-tip
test still passed with the wider clip. The four updated specimen PNGs were inspected.
No Linux or macOS run, and no human visual sign-off.

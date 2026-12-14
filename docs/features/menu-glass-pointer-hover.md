# Fill-only pointer hover on frosted menus

`look.glass = Some(Glass::DEFAULT.with_pointer_hover_fill_only())` draws pointer hover with
the normal fill through the whole fade. The default glass still adds its two contrasting
strokes when the fill is faint. The strokes help a person using the keyboard see which row
has been selected even when the highlight fill and the glass are the same colour. Keyboard
highlights keep this cue. High contrast uses its opaque accent highlight, and an application
that selects an opaque menu for reduced transparency keeps the usual opaque highlight.

Pass pointer motion to `Menu::pointer` or `Cascade::pointer` so the menu knows what moved the
highlight. When caching menu damage by highlighted row, include `Menu::pointer_hover_fill_only()`
so that a pointer moving onto the current keyboard row repaints it even when the row is the same.

Pixel tests cover both palettes and scales 1 and 1.5. They compare the default drawing with
the keyboard drawing frame by frame and check the fade, opaque states and input handoff.
The Windows pixel tests passed and the `menu-frosted-pointer-hover` specimens were inspected
at both scales. Strict Windows and Linux-target Clippy passed. Linux was cross-checked from
Windows. Native Linux and macOS execution and a live-window look remain unverified.

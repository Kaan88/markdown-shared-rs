# E1-6: a thin progress meter in high contrast

`slider::ProgressLook::thin_outline(true)` opts a thin contrast-form progress bar into the
existing one-device-pixel outside ring. The ring shows the whole range at zero, while the fill
inside it shows the fraction. The ring can extend outside the supplied rectangle. An explicit
`contrast_ring` setting takes precedence. The default look remains unchanged.

## What was run, and what was not

On Windows, `cargo test --release -p mdshared-ui --lib slider::progress_tests` passed the
pixel tests for zero, partial and full fills, both high-contrast palettes, and the existing
default look. At 125%, 150% and 200%, pixel tests check the ring and the unfilled interior.
Linux and macOS were not run, and the drawing was not seen by a person.

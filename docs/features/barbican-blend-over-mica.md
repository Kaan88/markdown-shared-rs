# A blended fill that fades over frosted chrome without a step (`gfx`, 2026-12-03, Barbican)

mdmail reported: "Blended fills over Mica chrome. `Painter::span`/`rbox_a`: with alpha < 1 the
pixel keeps the chrome mark (254) and stays see-through to Mica after `frost::key_out`; at
alpha 1 it writes 255 and becomes opaque. A hover fade therefore darkens the Mica tint for ~19
frames, then jumps to flat grey on the last frame (light d0d5df -> e2e2e2, dark 31343f ->
3a3a3a)." The Settings navigation hover was the case.

## The alpha convention

`frost::mark` sets the alpha byte of chrome to 254. `key_out` rewrites exactly the pixels whose
alpha is 254: the key colour is taken off, the pixel becomes premultiplied with the smallest
alpha that still gives its colour over the key, so over Mica `d` it shows `c + keep * (d - k)`.
Every other alpha (255 opaque, anything else already premultiplied) is left alone. Every opaque
span writes 255, so a menu, dialog or button over chrome is opaque to the pixel; a blended span
only changes colour bytes, so a shadow or dimming over chrome stays marked and see-through.
Both are wanted, which is why `rbox_a` itself cannot change.

## Cause

A fill at alpha below 1 over chrome is a colour blend that still counts as chrome: Mica shows
through it by `keep` of the blended colour. At alpha 1 the same call is opaque. Between the
last two frames the fill goes from "chrome tinted towards grey, backdrop showing" to flat grey.

## Fix (an addition)

`Painter::rbox_a_over_chrome(r, radius, colour, alpha)` and `fill_a_over_chrome`. Over a
chrome pixel it mixes the keyed chrome with the opaque fill as the compositor will show them,
with the same `anim::region::mix_pixel` that `Snapshot::crossfade_keyed` uses, so it is what
`snapshot` + `fade` gives, without the snapshot. It needs `set_frost_key`. At alpha 1 it is the
opaque fill exactly; at 0 nothing is drawn. Without a key, and on opaque pixels, it is
`rbox_a` pixel for pixel. Over a pixel already premultiplied by an earlier fill, it composites
all four bytes, keeping the colour channels within the resulting alpha.

Why this and not changing `rbox_a`: shadows, dimming and a menu's translucent edges rely on
blended-over-chrome keeping the mark, and an opaque fill must stay opaque (options a and b of
the report would change either). Why not documentation only: the opt-in call is small and the
snapshot copy is not needed. `fade_fill` (snapshot + fade) still works and is unchanged.

Caveat, as for `fade`: a mixed pixel is premultiplied with its own alpha, so ordinary text
drawn over it afterwards is wrong; draw the label and icon inside `Painter::over_chrome_ink`
(see [barbican-ink-over-chrome.md](barbican-ink-over-chrome.md)), or snapshot + fade.

## Values (test `a_hover_fade_over_chrome_has_no_step_in_light_and_dark`)

Hover fade of 20 frames, chrome keyed out and laid over Mica, largest step in any channel:

| | Mica | `rbox_a` | `rbox_a_over_chrome` |
|---|---|---|---|
| light | d6dce5 -> e2e2e2 | 9 or more (jump on the last frame) | at most 3 |
| dark | 252935 -> 3a3a3a | 9 or more | at most 3 |

Unchanged: `rbox_a`, `fill_a`, `rbox`, `fill`, shadows, text, `fade`; an opaque fill over
chrome (same pixels, tested); fills without a key or over opaque pixels.

## Verified

Run on Windows: `cargo test --release -p mdshared-ui --lib` (2268 passed, 0 failed, 83 ignored;
7 of them new), `cargo clippy --release -p mdshared-ui --all-targets -- -D warnings` and the same
with `--features recycle,media-session,notify,a11y,host,term` and `--features host`,
`cargo fmt --all`, `check-catalogue.sh`, `check-unsafe.sh`. Not run: the workspace-wide
commands, the host-feature test lines, Linux and macOS. Not seen by a person; not run in mdmail.
Rounded corners: edge pixels of a rounded fill are partial coverage, so they are mixed like any
blend and are premultiplied; only the interior is bit-identical to `rbox_a` at alpha 1.

The review follow-up ran pixel tests on Windows. These covered stacked fills, the reserved
chrome alpha value, and byte-for-byte compatibility for the plain blend and single fills over
chrome. The follow-up did not use a window or a backdrop compositor.

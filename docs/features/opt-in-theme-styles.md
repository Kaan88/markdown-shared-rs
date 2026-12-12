# Opt-in theme styles

`mdshared-ui` applications choose these looks per draw. Existing draw calls and the defaults
of the new look types keep the old pixels. Models, hit rectangles, accessibility, settings keys
and the window loop belong to the application. The new motion uses its existing animator and
the frame's time. Use stable IDs and honor the system's motion setting.

## Sprawl’s Theme options

This maps Sprawl’s shared `OPTS` and `PRESETS` on `origin/main` to the WinUI drawing in tag
`v1.0.16`. The design choices in `docs/plans/plan-polish.md` differ from the shipped
“Sprawl” preset. In particular, the plan chooses Ink, 4 / 8, Pills, Soft depth and 13 px lead
words where the shared default picks Tinted, 6 / 10, Rectangles, Flat and 12 px grey.
Lift and sink, Subtle and Outlined are common to both. Keep preset choice and migration in
Sprawl. The toolkit receives colours and looks after the app resolves those choices.

| Option | How to wire it |
| --- | --- |
| Backdrop | Existing. Map Solid, Mica and Acrylic to `Backdrop::{Off, Mica, Acrylic}`. Use `host::Cx::{set_backdrop, set_backdrop_veil, frost}`. In a window loop of your own, use `frost::Frost::sync` and `frost::WindowSystem`, mark the flat areas with `frost::mark` and present their converted pixels with `frost::key_out`. The toolkit invokes the real Windows DWM material. Unsupported or inactive windows and high contrast fall back to solid in the host. No system Mica or Acrylic on Linux or macOS. |
| Corners | Use `tokens::Sizes::{radius, radius_popup}` in app layout and pass radii to `Painter::{rbox, frame}` and `menu::Look::radius`. The new button, field, tick and chip draws take radii too. The WinUI triplets (bar, control, card) are (2, 4, 8), (3, 6, 10), (4, 8, 14), (3, 12, 16) and (0, 0, 0). Tick radii for the Square choice are 4, 5, 6, 7 and 0. |
| Chips | Added `chip::draw_choice` with `ChoiceStyle` and `Shape::{Pill, SoftPill, Rectangle(radius)}`. Lay out the label once with enough room for the selected semibold face. The existing `Chip` model is for removable or passive labels. |
| Tabs | Reuse existing `segments::{Segment, UnderlineState, underline_rects, selector_at}`. `draw_tabs_styled` adds pill faces and applies the selected motion and press look to either tab shape. |
| Controls | Added `field::FrameStyle::{Outlined, SoftFilled}` and the styled field and drop-down draws. `field::draw_frame` also wraps application-drawn controls, and `toggle::draw_toggle_styled` provides the filled track and white knob. Windows stock fields need real WinUI controls to inherit WinUI templates and OS resources. Sprawl can use `FrameStyle::Toolkit` for its existing toolkit look or host WinUI controls as an application decision. |
| Tick boxes | Added `check::draw_tick_styled` and `checkbox::draw_styled` with `TickShape::{Square, Round}`, `TickWell` and a stroked check or mixed mark. Tick input, including mixed state, is shared with the original drawing. |
| Bars | Existing. Draw the track with `Painter::rbox` and the percentage with `rbox_a` for Solid or `gradient` with `Along::X` for Gradient. The WinUI percentage fill uses 45% opacity and the gradient ends at the accent mixed 35% toward white (`gfx::mix`). Thin line uses the same track and fill in a 4 px band at the bottom. `slider::draw_progress_with` with `ProgressLook` also serves simple thin meters. |
| Selection | Existing. Draw the selected row fill with `table::draw_row_fill_rounded` and `Selection::Fill` or `Painter::rbox` with the app’s selected fill. For Accent bar and Both, draw a 3 px rounded accent mark with `Painter::rbox`, inset 1 px horizontally and 4 px from both ends as in WinUI. Keep the stripe behind Accent bar and use the selected fill behind Both. Under high contrast take the system pair from `tokens::selected`. |
| Press feedback | Added `surface::PressStyle::{LiftAndSink, PressIn, ClearFade, Faint}`, with `pose` and `animate`. Draw the sampled face with `Surface::draw`, or give it to `button::draw_styled` or `chip::draw_choice`. Styled tabs sample their own pose. Use the posed rectangle and `Pose::scale` to position any app-drawn icons or row labels, and keep the original hit rectangles. |
| Motion | Added `surface::MotionStyle::{Subtle, Lively, None}`. Tick strokes, switch knobs and tab lines use the caller’s animator. Sample separate travel and opacity values for `Menu::draw_in_theme_motion` or `dropdown::draw_dropdown_menu_styled`. To start at zero use `Animator::value_from` with `MotionStyle::{transition, fade}`. The geometry may overshoot in Lively. Use `platform::motion_reduced` or the host’s policy. |
| Finish | Added `surface::Finish::{SoftDepth, Flat}`. Use `Surface` with a `Depth` for cards, rows and buttons, and `surface::top_light` for individual faces or accent bars. `Painter::soft_shadow_tinted` uses the same Gaussian as `soft_shadow`, including for the accent-coloured primary shadow. Damage includes the old and new shadow extents. |
| Small text | Existing. Use `Painter::text` with 13 px and `Face::Ui` for Plain, or 12 px and the tertiary colour for Grey. For lead words use `Face::Semibold` and `Painter::measure` to continue in regular text. Where the note wraps, use `richtext::block::{BlockText, Span, RunStyle, RichLayouts, draw}` with the semibold lead span. |
| Text size | Existing. Multiply app font sizes by 1, 1.10 or 1.25 before calling `Painter::{measure, text, text_metrics}` or setting `richtext::block::BlockStyle`. Keep window DPI in `Painter::new` and scale the logical font sizes once. |
| Table density | Existing. Put `(base * text_scale).ceil()` in `rows::Rows::new` and use that height for table painting and hits. WinUI uses bases of 24, 28 and 32 logical px. |

## Drawing and verification

`Surface::damage` covers the press pose, including release overshoot, and its shadow.
`segments::styled_tabs_damage` includes pill-tab shadows beyond the row. The row still clips
the faces and labels. A renderer includes any focus mark it adds separately.
`Menu::theme_motion_bounds` covers the full reveal. The popup lays out once at the resting
scale. Pointer hits, the gap between cascading menus and the pointer's aim at a submenu
follow the last painted transform. A fully transparent popup treats presses as outside
clicks. Native system motion and high contrast take precedence where appropriate.

The hover and Faint washes use white in dark mode and black in light mode. A disabled selected
chip or pill tab keeps the accent face and dims its label in regular palettes. In high
contrast its label uses HighlightText, and a pill tab's count uses the reversed highlight pair.

For styled buttons the default outline follows the face's corner radius, with room for the
focus ring. Settled styled tick boxes reuse masks for the outline, check mark and top light
in the window's `Gfx`. The masks follow the size, scale, stroke geometry and fractional
position rounded to the nearest 1/64 device pixel, and share coverage across colours. When
the cache reaches 128 masks, the least recently drawn mask goes first. In-between frames
and strokes larger than 128 device pixels use the clipped path rasterizer. Outlines need
room for their stroke on both sides. `Gfx::release_caches` also releases these masks.

Run `cargo test --release -p mdshared-ui theme_styles_sheet -- --ignored` to write the
light and dark specimens at 1× and 1.5× to `target/specimen`. The specimens are for human
review. Pixel tests cover the opt-in fixes in both palettes at both scales. The default
controls, menu and shadow are also compared byte for byte against four goldens rendered from
`d6d2fa48` with fixed test fonts and grayscale glyphs.

Windows, Rust 1.99.1. The workspace run passed 5,841 tests and doctests, including 3,847
UI unit tests. The combined UI feature run passed 667, the host-only run passed 396 and
the preview-server run passed 43. The targeted run passed 30 style and underline tests, and
the specimen test wrote all four images. Formatting, all five Clippy configurations, the
three repository scripts and the pull request's changes-entry script passed. The two-second
Windows host example with accessibility also ran. Cargo's configured
build directory separates the renderer test executable from the engine, so the workspace run
used `MDV_ENGINE` pointing to the engine in this worktree's release output.
Linux and macOS runs and human visual review remain pending.

The stroke-cache follow-up passed 5,858 Windows workspace tests and doctests on Rust 1.99.1,
including all four pre-feature pixel goldens. The first workspace run met sandbox restrictions
in the registry, file ownership and ConPTY tests. All three passed on retry, and the workspace
rerun passed with normal Windows user permissions. The combined UI feature run passed 668,
the host-only run passed 397 and the preview-server run passed 43. Formatting, all five Clippy
configurations, the catalogue, unsafe-list and app-docs scripts, and the Windows text-sheet
and WebView example tests passed. The two-second host example drew and closed on its timer.
The specimen test wrote all four images. Linux and macOS were not run for the follow-up,
and the specimens have not been seen by a person.

# Windowed LongText for Purge (TK-27)

A request pane can wrap and select a single very long JSON line while keeping every selection offset in the original UTF-8. Pass the original request to the model, including its escapes and line endings.

```rust
use mdshared_ui::seltext::{LongText, SelectableText};

let mut model = SelectableText::new().with_windowed_wrap();
model.set_text(request_json);
let mut long = LongText::new();
```

The builder can also follow `set_text`. Use `LongText` for `frame`, `draw`, `lines_at`, `lines_at_caret` and `caret_rect`. Give the corrected `Frame::top` back to the scroller, and give the model fresh caret lines before a key. `set_wrap(Wrap::Words)` restores ordinary word wrapping. Setting `Wrap::Anywhere` again resumes windowed wrapping. Calling plain `seltext::draw` or `seltext::lines` still lays out the whole text.

With `SmoothScroll`, sample the scroll offset once with `offset_f64` and pass it to `LongText::frame`. Apply the layout correction with `scroll.shift_by(anim, id, frame.top - asked_top)` using the same animator and ID. Draw at `frame.top` and use `frame.height` for the next scroll sample. The correction moves the current offset and the destination together, so wheel notches already in flight keep their remaining travel and timing. Use `jump_to` for a deliberate jump such as End or a thumb drag. [Scroll correction details](scroll-shift-by.md)

`LongText` uses the whole-text path through 16 KiB. In larger texts, a logical line whose content exceeds 16 KiB is split at grapheme boundaries into slices of up to 4,096 source bytes. The split prefers ASCII whitespace, comma, closing bracket or closing brace near the end of the slice. Each slice starts on a fresh visual row, so a row at the seam can be short. The seam adds no text, line break or caret stop.

Every slice uses the logical line's base direction, determined during source indexing from its first strong character outside directional isolates. A line without a strong character defaults to left-to-right. A slice starting inside an Arabic or Hebrew JSON value therefore keeps the alignment of the surrounding JSON line. Parley still resolves joining, ligatures and the order of runs within each slice, so some punctuation can differ from a whole-line layout. Left and Right follow the original logical order, and a mixed-direction selection fills the selected clusters in visual order. A selected blank line or a line break folded into the preceding row carries a space-wide selection band.

A grapheme longer than a slice is displayed in fragments cut at UTF-8 character boundaries. The marks in those fragments may look different when shaped separately. Clicking and keyboard movement still treat the whole grapheme as one unit. Dragging and Shift selection work across slices that have never been drawn. Copy takes the exact original byte range.

The source index is built once per replacement. A height tree lets a cold jump start with the destination and its margins, including a jump to the end. `paragraphs()` counts source paragraphs and `shaped_paragraphs()` counts those whose slices have all been measured. `exact_height()` explicitly measures every slice. Width, face, size, scale and font context changes rebuild height estimates while keeping the source ranges and scroll anchor. Purge's 2 MiB request limit is a benchmark fixture.

## Verification

### Initial TK-27 benchmark

The TK-27 tests were run against a temporary builder that selected ordinary `Wrap::Anywhere`. All eleven failed at their regression assertions. The P7 tests and pixel comparisons cover the default drawing path. The ignored release test writes light and dark PNGs at scales 1 and 1.5 under the Cargo target directory's `specimen` folder.

```powershell
cargo test --release -p mdshared-ui --lib request_line_release_timings -- --ignored --nocapture
```

Windows 11 26H2 (26300.9974), Intel Core i7-14700KF, and Rust 1.99.1 in release. The benchmark used the Windows `Face::Mono` stack, headed by Cascadia Mono and Consolas, at size 13 in a 700 × 800 logical-pixel pane. Fonts were warmed separately. Each row has 20 samples per operation and 1,000 stationary redraws (50 per sample). Indexing includes `set_text` and setup of the first height estimates.

Each cell gives p50 / p95 in milliseconds.

| Scale | Bytes | JSON payload | Copy and index | First paint | Cold 50% jump | Cold end jump | Shift+Down | Redraw |
| ---: | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 64 KiB | Single token | 0.904 / 1.462 | 1.733 / 2.037 | 1.886 / 2.086 | 1.569 / 1.746 | 0.656 / 1.121 | 0.831 / 1.029 |
| 1 | 64 KiB | Punctuation-rich | 1.033 / 1.239 | 1.583 / 1.998 | 1.374 / 1.512 | 1.354 / 1.438 | 0.690 / 0.718 | 0.632 / 0.749 |
| 1 | 1 MiB | Single token | 14.296 / 15.927 | 1.707 / 1.772 | 1.798 / 1.952 | 1.493 / 1.822 | 0.633 / 0.697 | 0.810 / 0.902 |
| 1 | 1 MiB | Punctuation-rich | 16.605 / 18.732 | 1.640 / 2.231 | 1.415 / 1.903 | 1.522 / 1.721 | 0.701 / 0.750 | 0.664 / 0.853 |
| 1 | 2 MiB | Single token | 28.797 / 30.580 | 1.708 / 1.919 | 1.822 / 1.875 | 1.484 / 1.593 | 0.637 / 0.686 | 0.811 / 0.884 |
| 1 | 2 MiB | Punctuation-rich | 32.089 / 34.802 | 1.595 / 1.658 | 1.732 / 2.023 | 1.211 / 1.270 | 0.683 / 0.711 | 0.652 / 0.708 |
| 1.5 | 64 KiB | Single token | 0.878 / 0.923 | 2.515 / 2.945 | 2.540 / 2.724 | 2.238 / 2.390 | 0.624 / 0.642 | 1.564 / 1.686 |
| 1.5 | 64 KiB | Punctuation-rich | 0.998 / 1.193 | 2.187 / 2.562 | 1.912 / 1.988 | 1.911 / 2.012 | 0.687 / 0.714 | 1.198 / 1.398 |
| 1.5 | 1 MiB | Single token | 13.885 / 15.930 | 2.517 / 2.842 | 2.530 / 2.623 | 2.241 / 2.562 | 0.630 / 0.679 | 1.548 / 1.671 |
| 1.5 | 1 MiB | Punctuation-rich | 15.832 / 26.782 | 2.183 / 3.766 | 1.974 / 3.367 | 2.066 / 3.527 | 0.690 / 1.229 | 1.243 / 2.184 |
| 1.5 | 2 MiB | Single token | 28.395 / 33.112 | 2.468 / 2.965 | 2.534 / 2.822 | 2.191 / 2.368 | 0.634 / 0.653 | 1.547 / 1.877 |
| 1.5 | 2 MiB | Punctuation-rich | 33.029 / 48.305 | 2.156 / 3.818 | 2.332 / 4.067 | 1.826 / 3.176 | 0.698 / 1.276 | 1.246 / 2.216 |

The highest p95 was 4.067 ms for first paint or a cold jump, and 2.216 ms for a stationary redraw. Both met the 16 ms and 4 ms targets respectively. The deterministic checks also passed, including the 32 KiB budget for distinct source windows touched by a cold frame and draw.

All Windows checks in `AGENTS.md` passed, as did the full Windows CI command list, the catalogue and unsafe scripts, and the ignored release benchmark. The release workspace run passed 5,145 tests. The combined UI-feature run passed 508 tests, the host-only run passed 327, and the preview server run passed 22. The Windows example tests passed and the host sample drew and exited on its two-second timer. Linux and macOS were not run locally. The specimens have not been seen by a person.

### PR review follow-up

Four regression tests reproduce the review findings on the previous implementation and pass with the fixes. They cover a cut inside an Arabic and Hebrew JSON value and an opposite-direction control case, the selection bands on a blank row and a folded CRLF, and a seek just below the total in a height tree with three windows. The Windows release workspace run passed 5,149 tests, including the P7 controls and legacy pixel comparisons. All ten Windows checks in `AGENTS.md`, both repository scripts, the Windows example tests and the two-second host smoke test passed. The benchmark and specimens above are from the initial run. Linux and macOS were not run locally for the follow-up.

The Windows release workspace run after merging `main` passed 5,183 tests, including the four review regressions.

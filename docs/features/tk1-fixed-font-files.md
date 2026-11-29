# A fixed list of font files (`mdshared_text::fixed_fonts`, `Gfx::with_fonts`, `host::Config::fonts`, 2026-11-28, `feat/tk1-font-files`, roadmap TK1, Purge's TK-1)

Purge's broker draws its consent dialog in an elevated process, and the user reads it as the
truth about what will be deleted. Every other `Gfx` takes its fonts from the system's collection
by family name (`shared_fonts`, `UI_FAMILY`). Any process of the user can install a font for that
user alone under a name the list asks for ("Segoe UI Variable Text" on Windows 10, "Inter" on
Windows 11), and a font can draw any character as any other. Purge asked (its
`docs/TOOLKIT_REQUESTS.md`, TK-1) for a way to draw with three named files and nothing else.

**What was added.** All additive; every existing constructor draws as before.

```rust
// mdshared-text (crate root)
pub struct FixedFonts { /* private; Clone + Send + Sync, a clone shares the data */ }
#[non_exhaustive]
pub enum FixedFontsError {
    Read { file: PathBuf, error: io::Error }, // also InvalidInput: not a regular file
    NotAFont { file: PathBuf },
    Empty,
    TooLarge { file: PathBuf, len: u64 },
}
pub const MAX_FONT_FILE: u64 = 64 << 20;
pub fn fixed_fonts(files: &[&Path]) -> Result<FixedFonts, FixedFontsError>;
impl FixedFonts {
    pub fn has_glyph(&self, weight: f32, c: char) -> bool;               // one character alone
    pub fn undrawn(&self, weight: f32, text: &str) -> Vec<Range<usize>>; // clusters drawn as .notdef
    pub fn font_context(&self) -> parley::FontContext;    // a copy of the private collection
    pub fn families(&self) -> parley::FontFamily<'static>; // the family list a layout asks for
    pub fn family_names(&self) -> &[String];
    pub fn files(&self) -> &[PathBuf];
}
// mdshared-ui
impl Gfx { pub fn with_fonts(fonts: &FixedFonts) -> Gfx; }
impl Face { pub fn weight(self) -> f32; } // 600 for Semibold, 400 otherwise
impl host::Config { pub fn fonts(self, fonts: FixedFonts) -> Config; }
```

**Loading.** `fixed_fonts` asks each path's metadata without opening it and reads only a regular
file. A folder, a pipe or a device is `Read` with `ErrorKind::InvalidInput`, and a file over
`MAX_FONT_FILE` (64 MiB) is `TooLarge`. The opened handle is checked again, and at most the cap
plus one byte is ever read. The path is used as given: no search and no environment. A relative
path is relative to the current directory, as for any `std::fs` call. Each file is registered
with `Collection::register_fonts` in a fontique collection made with
`CollectionOptions { shared: false, system_fonts: false }`. Nothing else is set: no fallback for
any script, no generic family, no `add_fallbacks`.

Two files of one family (Segoe UI regular and semibold) become one family with two weights. The
family list is every family once, in the order of the files that brought them. It goes to parley
as a list of names (`FontFamily::List`), never as a CSS string, so a name is never parsed as a
generic. The first file that fails is the error: never a shorter list.

**Drawing.** `Gfx::with_fonts` is `Gfx::new` with another font context and that list for every
face (`Ui`, `Semibold` and `Mono` alike), and without `push_emoji_runs`. The host makes its one
`Gfx` through `gfx_for(&config)`, which uses `with_fonts` when `Config::fonts` was given. It
makes no other `Gfx`. An application's own measuring `Gfx` must be made the same way (Purge's
`ConsentApp::new` does). `FixedFonts`' `Debug`, and so `Config`'s, prints the number of files and
the family names, not the paths: a path under a user's profile names the user. The errors'
`Display` still names the file, as TK-1 asks.

**The escape rule, the toolkit's side.** A cluster no font covers is drawn with the `.notdef` of
the first font the layout's query yields: parley takes the first font when none covers a cluster
fully. There are two questions, and two answers.

- `FixedFonts::undrawn(weight, line)` is the one Purge should use for its lines (rule 2). It lays
  the whole line out with parley exactly as `Gfx::with_fonts` does and returns the byte ranges of
  the clusters that hold glyph 0. Parley picks one font per grapheme cluster: when no single file
  has a letter and its combining mark together, the first file that has part of it shapes it all
  and the rest is `.notdef`. With Purge's real files, `\u{430}\u{20dd}` is drawable character by
  character, but the mark draws as `.notdef` (the review found this). Purge escapes every
  character of each range for each face it draws the line in (`Face::Ui.weight()` and
  `Face::Semibold.weight()`). An escape is made of ASCII, so a second pass reports nothing.
  Because it asks parley itself, it stays right if parley's font selection changes.
- `FixedFonts::has_glyph(weight, c)` answers for one character standing alone. It walks the
  fontique query parley walks: the families in order; in each, the fonts the matching picks for
  the weight, then the family's default font. It looks the character up in those fonts'
  character maps. So a character only the regular file of the family has is `true` at 600, and
  the layout draws it from the regular file. It is right for Purge's rule 1, the fixed characters
  of its own words. It is not right for a line, because of clusters.

The painter adds one character of its own. `Painter::text` and `Painter::elide` end a line they
shorten with U+2026. Purge should add U+2026 to its rule-1 set (Segoe UI has it), or draw consent
lines with `max = f32::INFINITY` and wrap or shorten them itself. Shortening cuts between
characters, not clusters, so it can split a base from its mark or cut an escape short.

**Differences from Purge's proposal**, which Purge adapts to:

- `FixedFontsError` is `#[non_exhaustive]` (the compatibility rule: a later reason is a new
  variant), so a `match` on it needs a `_` arm. It has one more variant, `TooLarge`, and `Read`
  also covers a path that is not a regular file. It implements `Display` and `std::error::Error`.
- The `.notdef` drawn for a missing character is that of the first family's font *for the face's
  weight*: file 1's for `Face::Ui`, the semibold file's for `Face::Semibold`. Purge's request says
  "of file 1". It is never a glyph from outside the list either way.
- More public items than proposed: `undrawn` (the cluster-level check Purge's lines need),
  `MAX_FONT_FILE`, `font_context` and `families` (what `mdshared-ui` needs to lay out with the
  fonts), `family_names` and `files` (for a caller's checks and messages).
- `has_glyph` answers from the character maps only. A shaper that draws a missing character some
  other way (a no-break space as a space, a default-ignorable as nothing) is still `false`, which
  only errs towards escaping. `undrawn` reports what is really drawn.

**What Purge does to adopt it:**

1. Move the pin to the commit that carries this.
2. Call `fixed_fonts(&[segoeui, seguisb, seguisym])` once. An `Err` marks the toolkit dead, and
   the TaskDialog is used.
3. Use `Config::new(..).fonts(fonts.clone())`, and `Gfx::with_fonts(&fonts)` for the first
   measuring `Gfx` and in `ConsentApp::new`.
4. For rule 1, use `has_glyph` on both faces, and add U+2026 to the fixed characters.
5. For rule 2, use `undrawn` on each whole line, for both faces, instead of the per-character
   `fonts_have`. Escape every character of every reported range.
6. Add a `_` arm to any `match` on `FixedFontsError`.
7. In `xtask check-deps` rule 6, add `fixed_fonts`, `FixedFonts` and `FixedFontsError` (and
   `MAX_FONT_FILE` if it is used).
8. Run its planted per-user-font pixel test.

**Notes for the next person.** The test fonts are generated by
`crates/mdshared-text/testdata/fonts/gen.py` with fontTools, using a fixed date so the bytes
repeat. The glyphs are rectangles and a triangle, the repository's own, so there is no licence
question. `fixed-symbol.ttf` alone has the combining mark U+20DD, so `x\u{20dd}` is a cluster no
single file covers. The regular and semibold files have U+2026.

Purge's requirement 1 (a planted per-user font changes no pixel) is shown here by construction,
not by planting a font:

- The fixed collection, and a fixed `Gfx`'s own context before and after drawing, list only the
  files' families. A `FontContext::new()` would list the system's.
- There is no generic family and no fallback.
- Every glyph of a mixed-script, emoji and "Segoe UI Inter sans-serif" text comes from one of the
  files' bytes.

The crate-private, test-only `shared_fonts_loaded` sees only calls to `shared_fonts()` on the
current thread, so the family checks are the ones that count. Purge's own planted-font test is
still the real one.

Run on Windows 11 with Rust 1.99.1 (CI's) and `CARGO_TARGET_DIR=E:/mds-target/tk1-199`.

- All ten commands of AGENTS.md passed:
  - formatting and workspace Clippy;
  - workspace tests: 2,575 passed, 46 ignored (`mdshared-text` 56 passed and 1 ignored, 17 of them in `fixed`; `mdshared-ui` 1,218 passed and 36 ignored, 9 of them in `gfx::fixed`);
  - Clippy and tests with `recycle,media-session,notify,a11y,host,term`: 176 tests passed;
  - Clippy and `host::` tests with `host`: 59 passed, among them `the_host_makes_its_gfx_from_the_fixed_list_when_given_one`;
  - the preview server's checks and no-default `mdshared-app`'s Clippy.
- `check-catalogue.sh` passed.
- Clippy of `mdshared-text` and `mdshared-ui` (feature `host`) for `x86_64-unknown-linux-gnu`
  (stub `pkg-config`) and `x86_64-apple-darwin` passed: compiled, not linked or run.
- `examples/fixed_fonts.rs` ran with the test fonts and wrote `target/specimen/fixed_fonts.png`.
  The escaped lines are `C:\\u{65e5}\u{672c}\app.exe` (as Purge's request writes it) and
  `\u{78}\u{20dd}` for the uncovered cluster, while `A\u{20dd}` stays.

Not run: with Windows' own `segoeui.ttf`, `seguisb.ttf` and `seguisym.ttf` here (the review ran
the earlier `has_glyph` against them and found the cluster case), with a per-user font planted,
in a host window, on Linux or macOS. Not seen by a person.

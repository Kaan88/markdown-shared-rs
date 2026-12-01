# File parts of a note into existing notes (`mdshared_app::parts`)

Build one prompt from the source's non-blank lines and the destination outlines. The numbered
source is never shortened; if the prompt is too large, try with every destination reduced to
headings, then refuse with both byte counts. No path is needed. The app picks the eligible files,
supplies their headings, and keeps the source and numbered destinations in the same order when
reading the answer. `split::answer::check_ranges` uses the split's block boundaries but returns
strict range results per answer entry. The existing split plan still takes its original route.

A range's ends snap to block edges, and for filing (not for the split or `check_ranges`) each
list item is a block of its own: an item no deeper than the first item of its run starts a
block, keeping its continuation lines and deeper items, so a tight list of notes is filed item
by item instead of as one paragraph. An item that would start a new list must be able to
interrupt a paragraph as in CommonMark (some text after the marker, and numbered 1 if
ordered), so "born in" over "1984. He" stays one paragraph. Items inside block quotes are not
seen, and a fence indented four columns or more inside a nested item is not a fence here.

The plan has separate ticks for source ranges and new headings, whose words may be renamed.
The preview and proof preserve every original destination byte, including trailing blank lines
that follow an append. Only source lines, separating breaks, and the exact regenerated lines
of ticked headings may be added. A successful note write (or verified unchanged duplicate)
yields a `PlacedParts` receipt from `NoteEdit`; pass those receipts to `compose_source` and
`prove_source`. Later ticks cannot change what those receipts accounted for. If removal exposes
a new end in the source, drop its trailing blank lines and keep the original final-break style.

Ranges that touch opening YAML front matter or cut through a raw HTML block are refused and
counted. The block guard follows explicit quote markers and list indentation for fences and
CommonMark HTML types 1–5, not a full Markdown container parse. A thematic break does not open
a list. An unclosed fence or raw block cannot swallow an insertion just before its container
ends, and text found only inside a fence or raw block is not a duplicate.
Titles can follow front matter; heading matching considers alternative English and Turkish
plural stems, and new heading shortcodes stay literal in the Markdown reader and HTML output.

The Windows headless tests exercise the contract, including 400 generated answers and 400 byte
strings, random review edits, and parsing and rendering the filed headings as HTML. The review
regressions, including the follow-ups on byte preservation, hidden blocks, list fences, and
thematic breaks, failed when their fixes were disabled. In 100 timed release runs on a
200,000-byte source, 200 parts, fifty new headings and five destinations, checks took 0.73 ms
median (0.92 ms p95); composing and proving all output texts took 0.17 ms median (0.21 ms p95).
All ten AGENTS.md checks and the catalogue check passed on Windows with Rust 1.99.1. No model,
editor integration, or real-file writes are exercised here; Linux and macOS have not been run.

# "Put in…": a part moved to another note in review (`mdshared_app::parts::Plan::put_part`)

The plan edit behind mdedit's "Put in…" on a row of the File its parts card (mdedit's
`docs/ai-tasks-next-plan.md` 4.1, "Missed: Put in…"): the owner sends one part to another note
than the answer chose, and nothing is asked of the model again. The card's menu, list and field
are mdedit's and come with its pin move. Everything here is opt-in: a plan no part is put in
composes, proves and records exactly as before, and an application that does not call these
sees nothing change.

## What a move does

`Plan::put_part(index, to)` takes the part `index` of `Plan::parts` to one of three places
(`parts::Target`):

- `Target::Note(id)`: the end of the sent note `id`. A heading the answer gave the part, or the
  heading line it was under, is left behind: the part goes to the note's end.
- `Target::NewNote(row)`: a new note already in the plan (its row of `Plan::new_notes`), which
  must be ticked and not taken: a part put in a note that is not made would only stay in the
  source. The part joins that note's parts in source order, as the answer's parts do.
- `Target::Named(words)`: a new note named here. The words follow every rule of a new note's
  title from the answer and from a rename (`parse_new`, `Plan::rename_new_note`): cleaned as a
  heading's (no address, a letter or a digit, one line), the file name made from them
  (`new_note_file_name`); words that name a sent note (its file name or its first heading) put
  the part in that note; words or a file name a new note of the plan has put it in that note
  (the earliest, if two rows match); a file name the source's folder has is refused
  (`TitleFault::Taken`); and a new name makes a ticked row at the end of `Plan::new_notes`, at
  most `MAX_NEW_NOTES` live rows.

The part is ticked at its new place. The checks that described the answer's placement go (a
note not sent, a heading line that was not one, a refused heading, the new-note checks); those
about the part's own lines and the answer's confidence stay (`Snapped`, `Overlap`, `Trimmed`,
`NotSure`), and the checks of the new place are made again (`AlreadyThere` when the note holds
the lines already, an unclosed code or HTML block at the note's end or in the part's lines).

A new heading row or a new-note row whose last part leaves is retired: it is gone from
`Plan::headings` or `Plan::new_notes`, it composes nothing, and its number is not used again.
Leaving an empty row behind would show a note or a heading that can make nothing, with a tick
that does nothing; the answer's rows are never empty either.

`Part::by_hand()` is true for a part put by `put_part`, and `NewNote::by_hand()` for a note
named here (kept through a rename): an application says so on the row, and does not mark a
title the owner typed as the AI's words.

## Refusals

A refusal changes nothing in the plan. `PutFault`:

- `UnknownPart`, `UnknownNote` (no such sent note, or a new-note row that does not exist or was
  retired);
- `NotMade`: the new note is unticked or taken;
- `NoNewNotes`: a new note was asked of a plan made by `parse`, which has no folder listing to
  check a name with;
- `Title(TitleFault)`: the words, as a rename's;
- `Limit`: a new name past `MAX_NEW_NOTES`;
- `Blocked(Check)`: the part could not be ticked there, and the check says why (an unclosed
  block at the note's end, or one in the part's own lines).

To offer only the places a part can go, `Plan::can_put(index, to)` answers what `put_part`
would (the sent note or the row it lands in) without changing anything, and
`Plan::can_name(index)` whether a new note named here could take the part, whatever the words
(the plan makes new notes, has room for one more, and the part's lines can go into a new note).

## The proofs

A move is an edit of the plan, and nothing else changes: `compose_note`, `compose_new_note`,
`compose_source` and the proofs read the edited plan exactly as they read the answer's
placements. A moved part is still the source's own lines, byte for byte; a changed byte in it,
or an extra line, is refused by `prove_note` and `prove_new_note`; and a receipt composed before
a move no longer accounts for the part that left (`ProofError::InvalidReceipt`), so a source is
never cut by a receipt of an older plan. The record and undo are unchanged: a note named here is
a new note like the answer's, made, marked and removed by `runs::start_parts_new`,
`Record::mark_note_made` and undo as they are.

## API added

`mdshared_app::parts`: `Target`, `PutFault`, `Plan::{put_part, can_put, can_name}`,
`Part::by_hand`, `NewNote::by_hand`. No change to any existing signature, field or result; no
existing enum gained a variant.

## What was run

On Windows, Rust 1.99.1, on `feat/parts-put-in` with `main` at `f8b920b3` merged in: `cargo test
-p mdshared-app --lib parts::` (96 passed; the eleven `parts::put` tests among them: a part put
in another sent note, in a new note of the plan and in one named here; the title rules and
refusals; a note not made and the limit; a part blocked by an unclosed block at the note's end
or in its own lines; a plan from `parse`; a part the answer could not place; a note that already
holds the lines; `can_name`; the by-hand mark through a rename; the proofs and an old receipt
over an edited plan). Each piece of `put_part`, `can_put` and `can_name` was seen to fail a test
with it taken out (19 pieces in `put.rs`, and the mark kept through a rename in `new.rs`).
mdedit's card was built against this branch by a local `[patch]` and run there (its tests, its
shots). `cargo fmt --all --check`, `cargo clippy --release --workspace --all-targets -- -D warnings`
and the `--no-default-features` clippy of `mdshared-app` clean; `cargo test --release --workspace`
5,689 passed, one failed: `mdshared-md-render`'s `fixtures_match_the_goldens`, which fails on this
machine on `main` too and does not touch `mdshared-app`. Not run: Linux and macOS (CI). Nothing here draws, so nothing was seen by a person.

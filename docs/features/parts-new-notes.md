# File its parts may make new notes (`mdshared_app::parts::parse_new`, `runs::start_parts_new`)

The contract and the record behind mdedit's "File its parts makes new notes" (mdedit's
`docs/ai-tasks-next-plan.md` section 3, phases N1 and N2). The window, the card and the write
are mdedit's and come with its pin move. Everything here is opt-in: `parse`, `SYSTEM` and
`start_parts` are unchanged, and an answer with no `new` gives the plan `parse` gives (a test
compares the two, part by part, note by note, source by source).

## The answer and its checks (N1)

Where no sent note fits, a part may give `new`, the words of a new note's title, in place of
`note`. The application asks with `SYSTEM_NEW` (which says so, and to give every part a title
when no destination is sent) and reads the answer with `parse_new(answer, source, notes,
folder)`, where `folder` is the names of the files in the source's folder, listed once when the
plan is made. With no destination at all the request is the source alone (`request(.., &[])`).

The checks, none of which can panic:

1. The words are cleaned as a new heading's are (`heading::clean`: 512 bytes read, controls and
   invisible marks out, one line, `#`s off the ends, 80 characters, no address, a letter or a
   digit). Words that fail are no title: the part stays in the source, and its row says why
   (`NewCheck::NoTitle(TitleFault)`).
2. The file name is `new_note_file_name(words)`: the split's `note_slug`, leading dots off (no
   hidden file), a `.md` or `.markdown` the words ended in off (no `notes.md.md`), the
   library's `folder_name` (no character a file system refuses, no device name, 64 characters),
   then `.md`. No letter or digit left gives no name (`TitleFault::NoName`); words that pass
   check 1 always keep one, so this is a guard, tested on the function.
3. Words that name a sent note, by the heading key against its file name's stem or its first
   heading, or by the same file name, file the part at the end of that note
   (`NewCheck::SentNote`); the answer's `under` and `heading` are not read for it.
4. Parts whose words have one key, or one file name, share one new note: the first spelling in
   source order, the parts in source order.
5. A file name the folder has, in any case, and the source's own name, give a row that cannot be
   ticked (`NewNote::taken`). No number is added to the name.
6. At most `MAX_NEW_NOTES` (50) new notes; the parts of further titles stay in the source
   (`NewCheck::Limit`), and `Plan::over_new_notes` counts the titles.
7. `Plan::compose_new_note(row)` makes the text: `# ` and the escaped words, a blank line, the
   parts in source order, a final line break, all breaks the source's, no byte order mark.
   Between two consecutive parts the separator is a blank line, except that two parts are
   written with a single line break, as one tight list, when all three of these hold: the
   last line of the earlier part and the first line of the later are list items with the same
   mark (`-`, `*`, `+` for a bullet, `.` or `)` for an ordered item) and the same content
   column (`scan::list_item`, the filing scanner's own reading of a line, so a quote marker,
   four spaces of indent or a thematic break is no item); no line of either part is blank;
   and the source line directly before the later part's first line is not blank. Anything
   else at the seam — a paragraph, a heading, a fence, a different mark or delimiter, a
   deeper or shallower item, a blank inside a part, a blank before the seam — keeps the blank
   line, which is never wrong Markdown; when unsure, the blank stays. When the first part
   starts on a level-1 heading of the source (the application's heading list, ATX or setext),
   no title line is written (`NewNoteEdit::title_added` is false) and the file is still named
   from the words.
8. Before the text is handed out it is proved (`prove_new_note`): the file name is the row's and
   is made again from its words; the title line, made again from the words, is the one in the
   text; the rest is the source's lines of the ticked parts, byte for byte, with only the app's
   breaks between. One changed byte fails it.

A part with both `note` and `new` is filed as `note` says (`NewCheck::NoteWon`). A part of a new
note can still carry `NotSure`, `OpenSourceFence` and `OpenSourceHtml`, as any part can.

**The review.** A new note is a row (`Plan::new_notes`) with its own tick
(`set_new_note_ticked`, `untick_new_notes`), separate from its parts' ticks: unticking it keeps
its lines in the source, and ticking it again brings back the parts that were ticked.
`Plan::part_moves(i)` says whether a part leaves the source; `stays` follows it.
`rename_new_note(row, words)` applies checks 1 to 5: bad words or a taken name change nothing
(`Err(TitleFault)`); words that name a sent note send the parts there and retire the row
(`Renamed::Note`); words another row has merge the two into the earlier row (`Renamed::Row`). A
taken row renamed to a free name is ticked.

**The write.** A made note's receipt (`NewNoteEdit::placed`, `PlacedParts::new_note()`) goes to
`compose_source` with the sent notes' receipts. A note that was not made has no receipt, so its
lines stay in the source.

## The record and undo (N2)

`runs::start_parts_new(library, instruction, sent, source, notes, new_notes, listed_in)` saves
the record before anything is written, at `RECORD_VERSION_NEW_NOTES` (2), with each planned note
(`PartsNewNote`: its path, beside the source; the digest of the text it will have; its ranges;
its section and link line) not yet made. `listed_in` is the library file that lists the source
(the link lines go there), required when a note has a line. New notes must be `.md` files in the
source's folder, not the source, a destination or each other. With no new note the record is
`start_parts`'s, at version 1.

The order is the plan's 3.6: the record; each note with `files::create_new` (never over a file)
and then `Record::mark_note_made`, which marks it only when the file there has the planned
bytes; the link lines; the destinations; `save_parts_outcome`, which now also drops the new
notes that were not made; the source last.

Undo (`prepare`, `undo`, `undo_with`): the source goes back first, or is found already original;
a changed or missing source blocks everything, as before. Only then are the run's link lines
taken out of `listed_in` (through the application's gate) and each made note removed (through
its bin), and only while it holds the bytes the run wrote and no library line lists it. A made
note changed since is kept with its line (`UndoPlan::kept`); one another line lists stays
(`held`). A note the run wrote but did not mark (it died in between) is never removed. A record
that says it made a file that is not a `.md` beside the source, a destination, or a version-1
record that says it made anything, is not acted on at all. A bin failure leaves the record
`undo pending`. The question's sentence names the notes that go and the ones kept.

**Older readers.** mdedit 1.7.0 and 1.7.1 (toolkit `7613c96`) read only version 1. They list a
version-2 record as a newer version's and never read it, so their undo cannot put the source
back and leave the new notes. This reader reads version 2 only for `parts`.

## The review of mdedit #51 (2026-12-12)

The toolkit's findings of that review (1, 4 to 9, 17); mdedit's own (2, 3, 10 to 16, 18) come
with its pin move, on the calls named at the end of this section.

- **No replace at the last instant (1).** `files::create_new` put its temporary under the name
  by a check and then a rename, so a file another program made there in between was replaced.
  The last step is now the first of these the system and the file system can do: with the
  `full` feature, a rename that refuses a taken name (`MoveFileExW` without
  `MOVEFILE_REPLACE_EXISTING` on Windows, with the `\\?\` form for a long path;
  `renameat2(RENAME_NOREPLACE)` on Linux x86-64 and ARM64; `renamex_np(RENAME_EXCL)` on
  macOS), in `files/no_replace.rs`; then a hard link and the temporary's name removed; and only
  where neither exists (FAT without `full`, an old share) the check and rename of before, which
  the doc comment says. A name taken then is `AlreadyExists`, the other file is left as it was,
  and no temporary stays.
- **255 bytes (17).** `new_note_file_name` cuts the stem to 252 bytes at a character's edge,
  then before any space or dot the cut left at its end, and adds `.md`: 64 characters of four
  bytes each were 259 bytes, past what Linux and macOS take in a name.
- **One file name per live row (5).** `Plan::rename_new_note` finds every row the new words
  match (by key or by file name) before it changes anything, and merges them all into the
  earliest, which keeps its spelling and tick. Fruit / Cats / Cat.md with Fruit renamed "Cat"
  is one row, `cat.md`, with all three parts.
- **A later run's note (4).** `claimed_later` also opens later parts records and counts the new
  notes they made (not their destinations, which were there before them). Undo of an earlier
  parts run leaves such a note and its line (`UndoPlan::later`, `UndoReport::later`), and the
  question says so.
- **The whole library read (8).** Undo of a parts run with made notes refuses, touching nothing,
  when the plan finds the library read in part, as undo of every other run does. When it can
  only be read in part after the plan (the source is back by then), every line and made note
  stays, the report says why, and the run stays "undo pending".
- **Receipts checked again (6).** `Record::parts_receipts_changed()` names each made note that
  does not hold its digest, and each destination that holds neither what the run wrote nor its
  original (gone or unreadable included). `save_parts_outcome` refuses with `InvalidData`,
  naming them, while it names any destination not passed as failed or any made note, and then
  changes nothing. The application calls `parts_receipts_changed` again just before the source
  write and leaves the source whole when it names anything. A destination back at its original
  is not named: whether the application wrote it is the application's to know.
- **The lines a run added (7).** `Record::link_made_notes(path, library, gate)` is step 3 of the
  plan's 3.6, done through the application's gate and recorded. When the gate adds the made
  notes' lines, the library file's text from before is kept beside the text the add left
  (`Added`, as a run of Write notes keeps it), and undo gives the file back byte for byte (line
  ends, last line, blank lines) while it holds what the add left. When the gate refuses, the
  record forgets those lines (one record write), so undo takes out no line of the owner's that
  reads the same. A record of an application that adds the lines itself is undone as before.
- **The file checked is the file binned (9).** A file handed to a bin by path is read again
  inside the disposal, just before, and kept (in `bin_failures`, the run pending) when it no
  longer holds the bytes undo checked; this applies to every run kind's bin. New
  `Bin::removes_for_good_at(path)` (default `removes_for_good()`): a bin that says it would
  remove that file for good (the Recycle Bin on a drive with none) is not handed it; undo asks
  `may_remove` and removes it through the handle it read the bytes by, and for an unsigned
  record only inside the library folder pinned before the plan. What remains: a save between
  undo's last read and the bin's own open still goes to the bin, where it can be taken back
  from. No handle can be held across the bin's call, which must be free to move the file
  ([ROADMAP](../ROADMAP.md), "Filing parts into new notes").

**What mdedit calls on the new pin.** In place of its own add of the made notes' links,
`record.link_made_notes(&record_path, &library, &mut gate)`, after the notes are made and
marked and before the destinations. Just before the source write,
`record.parts_receipts_changed()`: when it names any file, the source is not written and the
window says which note changed (`save_parts_outcome` already refuses on the same files). Its
`recycle::ForUndo` keeps the typed `BinRefusal` of `recycle_refusal` (not its text), answers
`removes_for_good_at(path)` with `true` for `BinRefusal::NoBin`, and no longer deletes by path
in `recycle`: it refuses there instead, and undo keeps the file. Its `SparingUnsaved` passes
`removes_for_good_at` through to the bin it wraps; without that, the default
(`removes_for_good()`, false) hides the inner bin's answer. Its `may_remove` needs nothing: the
default asks its `may_write`, which already refuses a note a tab holds unsaved.

## API added

`mdshared_app::parts`: `SYSTEM_NEW`, `MAX_NEW_NOTES`, `parse_new`, `new_note_file_name`,
`NewNote` (`words`, `file_name`, `ticked`, `taken`, `line()`), `NewCheck`, `TitleFault`,
`Renamed`, `NewNoteEdit`, `Part::{new_note, new_checks}`, `Plan::{new_notes, over_new_notes,
part_moves, set_new_note_ticked, untick_new_notes, rename_new_note, compose_new_note,
prove_new_note}`, `PlacedParts::new_note`.

`mdshared_app::runs`: `RECORD_VERSION_NEW_NOTES`, `PartsNewNote`, `start_parts_new`,
`Record::mark_note_made`; from the review of mdedit #51, `Record::parts_receipts_changed`,
`Record::link_made_notes` and `Bin::removes_for_good_at`.

Changed for every caller, without opting in: `Part::can_tick` is also true for a part of a new
note (none exist in a plan from `parse`); `Record::from_json` reads a version-2 parts record
(no version-2 record existed before); `Record::parts_sentence` adds `(n new)` for a record with
new notes; the undo question of a parts run adds the made notes' sentences when there are any.
From the review of mdedit #51, each making an existing promise true: `files::create_new` never
replaces a file made under the name at the last instant (`AlreadyExists`); `new_note_file_name`
gives at most 255 bytes; `Plan::rename_new_note` merges every matching row;
`save_parts_outcome` refuses while a receipt's file has changed; undo of a parts run leaves a
later parts run's note and refuses while the library is read in part; and undo of every run
kind keeps a file saved over between its check and the bin.

## What was run

On Windows, Rust 1.99.1: `cargo test -p mdshared-app` (the parts tests: one per check, the
review's ticks and renames, the receipts, 500 generated hostile answers; the runs tests: the
record, the marking, the outcome, undo whole, a changed note, a source that cannot go back, a
run that died before marking, records that name files a run could not have made, the version
gate, and the 1.7.1 reader's gate copied from `7613c96`). Each check's test was seen to fail
with its fix taken out. Once by hand: the real `7613c96` crate's `list_all`, `load` and `prune`
on a library holding a version-2 record: listed as newer, not read, not pruned, the file
unchanged (not committed). Not run: Linux and macOS (CI), and nothing of mdedit's (its window
and write come with its pin move). Not seen by a person: nothing here draws.

The tight join of check 7 (2026-12-11): the parts tests above, the tight-join tests added with
it (items of one tight source list, adjacent and with other parts filed between; a blank on
the seam and a blank inside a part; two different lists at the seam; a nested item at the
seam; a paragraph part before a list part; CRLF; the proof's one-byte refusal and the blank
the join left out), and a scan test that `list_item` and the boundary scanner `enter` agree
wherever `enter` steps into a list, against 4,000 generated lines. The three rules of the
join were each seen to fail their tests with that rule taken out (the walk's join out, the
blank rules out, the kind and column rule out). `cargo fmt --all --check`, `cargo clippy
--release --workspace --all-targets -- -D warnings` and `cargo test --release --workspace`
clean on the final head (the mdshared-md-render golden page-size test fails on this machine
on `origin/main` too). Not run: Linux and macOS (CI), mdedit's own runs (its window and write
come with its pin move), and nothing here draws, so nothing was seen by a person.

The review of mdedit #51 (2026-12-12), on Windows, Rust 1.99.1: one test or more per finding,
each seen to fail with its fix taken out (the plain rename put back; the cut out; the merge cut
back to one row; either half of `claimed_later`'s change out; each half of the library check
out; the receipts check out; `Added` not kept, and the lines not forgotten; the re-read before
the bin out, and the `removes_for_good_at` branch out). `cargo test -p mdshared-app runs::`
(242 passed), then fmt, clippy (workspace and `mdshared-app --no-default-features`) and the
workspace tests on the final head. The no-replace rename for Linux and macOS was type-checked
from Windows with clippy (`--target x86_64-unknown-linux-gnu` and `x86_64-apple-darwin`):
compiled, not linked, not run (CI runs them). Not run: mdedit on the new pin.

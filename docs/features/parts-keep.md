# Keep a filed part in the source

Use `parts::Plan::set_part_kept` with the part's review index. The mark survives a destination
change and does not change the tick or destination text. The ordinary destination composer
and proof verify the exact source lines. The source composer and proof still verify the
receipts, then exclude marked parts from the cuts. When every receipt is for a kept part,
there is no source replacement to write. Passing `remove = false` keeps all the source lines.

`runs::start_parts_with_kept` accepts the planned copied ranges through `PartsOptions`. They
must match planned parts. The signed record writes `kept_parts` as one-based inclusive pairs.
The outcome drops ranges for destinations left out of the record. Read the ranges through
`Record::parts_kept`. The field is optional and the record versions, existing constructors
and undo rules are unchanged. A mixed run can use `Record::write_parts_source` to save the
outcome, cut the source and close under one lock.

Tests cover exact destination proofs, mixed receipts, an all-kept receipt, clearing a mark,
a signed record through the locked write and undo, and an invalid range refused before the
record is created.

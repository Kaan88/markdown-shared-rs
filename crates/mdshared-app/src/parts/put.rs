//! "Put in…": the review sends one part to another note than the answer chose, without asking
//! again. The move is an edit of the plan, so everything the plan composes after it (each
//! note's text, a new note's text, the source) is composed and proved from it exactly as from
//! the answer's own placements: a moved part is still the source's own lines, byte for byte.
//!
//! A part goes to the end of a sent note, into a new note already in the plan, or into a new
//! note named here. A name follows the rules of a new note's title from the answer and from a
//! rename ([`super::parse_new`], [`Plan::rename_new_note`]): words that name a sent note put it
//! there, words another new note has put it in that note, and a file name the folder has is
//! refused. A part is put only where it can be ticked, and it is ticked there. A new heading or
//! a new note whose last part leaves is retired: its row is gone and its number is not reused.

use super::compose::contains_part;
use super::new::{NewNote, Renamed, TitleFault, new_note_file_name, same_group};
use super::{Check, MAX_NEW_NOTES, Part, Plan, heading, scan, update_open_blocks};

/// Where "Put in…" sends a part ([`Plan::put_part`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target<'a> {
    /// The end of the sent note with this number.
    Note(usize),
    /// The new note at this row of [`Plan::new_notes`]. It must be ticked and not taken: a part
    /// put in a note that is not made would only stay in the source.
    NewNote(usize),
    /// A new note named here, by the words of its title.
    Named(&'a str),
}

/// Why a part cannot be put somewhere. The plan is left as it was.
#[derive(Clone, Debug, PartialEq)]
pub enum PutFault {
    /// There is no such part.
    UnknownPart,
    /// There is no such sent note, or the new-note row does not exist or was retired.
    UnknownNote,
    /// The new note is unticked, or a file of its name is in the folder: it is not made.
    NotMade,
    /// The plan was made by [`super::parse`]: it has no folder listing to check a new name with.
    NoNewNotes,
    /// The words are no title, or a file of that name is in the folder ([`TitleFault::Taken`]).
    Title(TitleFault),
    /// The plan already has [`MAX_NEW_NOTES`] new notes.
    Limit,
    /// The part cannot be ticked there: this check says why (an unclosed code or HTML block at
    /// the note's end, or one in the part's own lines).
    Blocked(Check),
}

/// Where a part would go, resolved, before the plan is changed.
enum Dest {
    Note(usize),
    Row(usize),
    NewRow(NewNote),
}

impl Plan {
    /// Whether [`Plan::put_part`] would put the part `index` at `to`, and where: the sent note
    /// ([`Renamed::Note`]) or the new-note row ([`Renamed::Row`], the next row number for a note
    /// named here that no row has yet). Changes nothing. For a list of places to offer.
    pub fn can_put(&self, index: usize, to: Target<'_>) -> Result<Renamed, PutFault> {
        let (dest, _) = self.put_check(index, to)?;
        Ok(match dest {
            Dest::Note(id) => Renamed::Note(id),
            Dest::Row(row) => Renamed::Row(row),
            Dest::NewRow(_) => Renamed::Row(self.new.rows()),
        })
    }

    /// Whether the part `index` could be put in a new note named here, whatever the words: the
    /// plan makes new notes ([`super::parse_new`]), it has fewer than [`MAX_NEW_NOTES`], and the
    /// part's own lines can go into a new note. Words can still be refused
    /// ([`PutFault::Title`]), and words that name a sent note or a new note the plan has put
    /// the part there, even at the limit. Changes nothing. For offering "New note…".
    pub fn can_name(&self, index: usize) -> Result<(), PutFault> {
        self.parts.get(index).ok_or(PutFault::UnknownPart)?;
        if !self.new.on() {
            return Err(PutFault::NoNewNotes);
        }
        if self.new_notes().count() >= MAX_NEW_NOTES {
            return Err(PutFault::Limit);
        }
        self.moved(index, None).map(drop)
    }

    /// Puts the part `index` at `to` ("Put in…"), ticked: at the end of a sent note (its
    /// heading, if the answer gave it one, is left behind), or into a new note, appended to its
    /// parts in source order. Words name a new note as a rename's do: a sent note's name puts
    /// the part there, a name a new note has puts it in that note (the earliest, if two rows
    /// match the words), and a new name makes a ticked row at the end of [`Plan::new_notes`].
    /// The checks that described the answer's placement are dropped; those about the part's
    /// lines and the answer's confidence stay. A new heading or new-note row with no part left
    /// is retired. A refusal changes nothing.
    pub fn put_part(&mut self, index: usize, to: Target<'_>) -> Result<Renamed, PutFault> {
        let (dest, moved) = self.put_check(index, to)?;
        let (old_heading, old_row) = self
            .parts
            .get(index)
            .map(|p| (p.heading, p.new_note))
            .ok_or(PutFault::UnknownPart)?;
        let to = match dest {
            Dest::Note(id) => Renamed::Note(id),
            Dest::Row(row) => Renamed::Row(row),
            Dest::NewRow(note) => Renamed::Row(self.new.push_row(note)),
        };
        if let Some(part) = self.parts.get_mut(index) {
            *part = moved;
        }
        if let Some(h) = old_heading
            && !self.parts.iter().any(|p| p.heading == Some(h))
            && let Some(slot) = self.headings.get_mut(h)
        {
            *slot = None;
        }
        if let Some(row) = old_row
            && !self.parts.iter().any(|p| p.new_note == Some(row))
        {
            self.new.retire_row(row);
        }
        Ok(to)
    }

    fn put_check(&self, index: usize, to: Target<'_>) -> Result<(Dest, Part), PutFault> {
        self.parts.get(index).ok_or(PutFault::UnknownPart)?;
        let dest = self.put_dest(to)?;
        let mut moved = self.moved(
            index,
            match &dest {
                Dest::Note(id) => Some(*id),
                Dest::Row(_) | Dest::NewRow(_) => None,
            },
        )?;
        if let Dest::Row(row) = &dest {
            moved.new_note = Some(*row);
        }
        Ok((dest, moved))
    }

    /// The part `index` as it would be at the end of the sent note `note`, or in a new note
    /// (`None`: its row is set by the caller), ticked; or why it cannot be ticked there.
    fn moved(&self, index: usize, note: Option<usize>) -> Result<Part, PutFault> {
        let part = self.parts.get(index).ok_or(PutFault::UnknownPart)?;
        let mut moved = part.clone();
        moved.checks.retain(|c| {
            matches!(
                c,
                Check::Snapped { .. } | Check::Overlap | Check::Trimmed | Check::NotSure
            )
        });
        moved.new_checks.clear();
        moved.under = None;
        moved.heading = None;
        moved.by_hand = true;
        match note {
            Some(id) => {
                let note = self.notes.get(id).ok_or(PutFault::UnknownNote)?;
                moved.note = Some(id);
                moved.new_note = None;
                if contains_part(note, &self.source, moved.range.clone()) {
                    moved.checks.push(Check::AlreadyThere);
                }
                update_open_blocks(&mut moved, note, self.source_open);
            }
            None => {
                moved.note = None;
                // The row that will be the new note's (a new one's is pushed at the end);
                // `can_tick` only asks that it is some.
                moved.new_note = Some(self.new.rows());
                if let Some(open) = self
                    .source_open
                    .filter(|open| moved.range.contains(&open.line()))
                {
                    moved.checks.push(match open {
                        scan::Open::Fence(_) => Check::OpenSourceFence,
                        scan::Open::Html(_) => Check::OpenSourceHtml,
                    });
                }
            }
        }
        if !moved.can_tick() {
            let why = moved
                .checks
                .iter()
                .find(|c| {
                    matches!(
                        c,
                        Check::OpenFence
                            | Check::OpenSourceFence
                            | Check::OpenHtml
                            | Check::OpenSourceHtml
                    )
                })
                .cloned()
                .unwrap_or(Check::UnknownNote);
            return Err(PutFault::Blocked(why));
        }
        moved.ticked = true;
        Ok(moved)
    }

    fn put_dest(&self, to: Target<'_>) -> Result<Dest, PutFault> {
        match to {
            Target::Note(id) if id < self.notes.len() => Ok(Dest::Note(id)),
            Target::Note(_) => Err(PutFault::UnknownNote),
            Target::NewNote(_) | Target::Named(_) if !self.new.on() => Err(PutFault::NoNewNotes),
            Target::NewNote(row) => {
                let note = self.new.row(row).ok_or(PutFault::UnknownNote)?;
                if !note.ticked || note.taken {
                    return Err(PutFault::NotMade);
                }
                Ok(Dest::Row(row))
            }
            Target::Named(words) => {
                let words = heading::clean(words)
                    .map_err(|fault| PutFault::Title(TitleFault::of(fault)))?;
                let file = new_note_file_name(&words).ok_or(PutFault::Title(TitleFault::NoName))?;
                let key = heading::key(&words);
                if let Some(id) = self.new.sent_note(&key, &file) {
                    return Ok(Dest::Note(id));
                }
                if self.new.is_taken(&file) {
                    return Err(PutFault::Title(TitleFault::Taken));
                }
                if let Some((row, note)) = self
                    .new_notes()
                    .find(|(_, n)| same_group(Some(n), &key, &file))
                {
                    if !note.ticked {
                        return Err(PutFault::NotMade);
                    }
                    return Ok(Dest::Row(row));
                }
                if self.new_notes().count() >= MAX_NEW_NOTES {
                    return Err(PutFault::Limit);
                }
                Ok(Dest::NewRow(NewNote::named(words, file, key)))
            }
        }
    }
}

#[cfg(test)]
#[path = "put_tests.rs"]
mod tests;

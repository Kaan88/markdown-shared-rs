//! Compose bytes from three origins: unchanged destination bytes, whole source lines, and
//! regenerated headings. Check the composed text again against these origins before returning it.

use super::{Destination, NewHeading, Part, Plan, Snapshot, heading};
use crate::split::Lines;
use std::{cmp::Reverse, ops::Range, sync::Arc};

/// A checked destination preview. Heading line numbers are for marking just the new words
/// in the review, not for saving as part of the note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteEdit {
    /// The whole proposed new text, including the original byte order mark if present.
    pub text: String,
    /// The one-based lines of new headings actually written, in order.
    pub heading_lines: Vec<usize>,
    /// The receipt for these exact contents. Keep it only if this edit was successfully
    /// written, or the unchanged text was verified. A later tick does not change it.
    pub placed: PlacedParts,
}

/// The source parts accounted for by one proved destination edit. This includes verified
/// duplicates as well as new insertions. Only composing an edit makes a receipt.
#[derive(Clone, Debug)]
pub struct PlacedParts {
    pub(super) plan: Arc<()>,
    pub(super) note: usize,
    pub(super) parts: Vec<usize>,
    /// The receipt of a new note ([`Plan::compose_new_note`]): `note` is its row.
    pub(super) new: bool,
}

impl PartialEq for PlacedParts {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.plan, &other.plan)
            && self.note == other.note
            && self.parts == other.parts
            && self.new == other.new
    }
}

impl Eq for PlacedParts {}

impl PlacedParts {
    /// The destination number of the proved edit, or for a new note's receipt its row in
    /// [`Plan::new_notes`] ([`PlacedParts::new_note`] tells them apart).
    pub fn note(&self) -> usize {
        self.note
    }

    /// The new note's row, for the receipt of a new note that was made; `None` for a sent note.
    pub fn new_note(&self) -> Option<usize> {
        self.new.then_some(self.note)
    }

    /// The indices in [`Plan::parts`] actually accounted for by the edit, in source order.
    pub fn parts(&self) -> &[usize] {
        &self.parts
    }
}

/// The proposed text did not pass the proof; do not write it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProofError {
    /// This destination number was not sent.
    UnknownNote,
    /// The proposed bytes do not match what the checked, ticked plan permits.
    DifferentText,
    /// The plan could not supply the original bytes, a whole source line, or a safe heading.
    InvalidPlan,
    /// A receipt belongs to another plan, or two receipts for one note disagree about
    /// the parts it received. Supply only the receipt for the edit that was kept.
    InvalidReceipt,
}

fn comparable(line: &str) -> &str {
    line.trim_end_matches([' ', '\t'])
}

// A contiguous run, not just a subsequence. Search in linear time even for repeated lines.
pub(super) fn find_part(
    dest: &Destination,
    source: &Snapshot,
    range: Range<usize>,
    exact: bool,
) -> Option<Range<usize>> {
    if range.is_empty() || range.len() > dest.doc.total() {
        return None;
    }
    let compare = if exact { |line| line } else { comparable };
    let lines: Vec<_> = range.filter_map(|i| source.line(i).map(compare)).collect();
    let mut prefixes = Vec::with_capacity(lines.len());
    prefixes.push(0);
    let mut matched = 0;
    for line in lines.iter().skip(1) {
        while matched > 0 && lines.get(matched) != Some(line) {
            matched = prefixes.get(matched - 1).copied().unwrap_or(0);
        }
        if lines.get(matched) == Some(line) {
            matched += 1;
        }
        prefixes.push(matched);
    }
    matched = 0;
    for i in 0..dest.doc.total() {
        let line = dest.doc.line(i).map(compare);
        while matched > 0 && lines.get(matched).copied() != line {
            matched = prefixes.get(matched - 1).copied().unwrap_or(0);
        }
        if lines.get(matched).copied() == line {
            matched += 1;
            if matched == lines.len() {
                let start = (i + 1).saturating_sub(matched);
                if !dest.inside_block(start) {
                    return Some(start..i + 1);
                }
                // A hidden match is not proof of a copy. Continue the search: a
                // later (possibly overlapping) match may start outside the block.
                matched = prefixes.get(matched - 1).copied().unwrap_or(0);
            }
        }
    }
    None
}

struct Block<'a> {
    at: usize,
    parent_level: u8,
    heading: Option<(usize, &'a NewHeading)>,
    parts: Vec<&'a Part>,
}

enum Piece<'a> {
    Old(&'a str),
    Source(&'a str),
    Heading(&'a NewHeading),
    Break(&'static str),
}

impl Piece<'_> {
    fn bytes(&self) -> Result<std::borrow::Cow<'_, str>, ProofError> {
        use std::borrow::Cow::{Borrowed, Owned};
        Ok(match self {
            Self::Old(s) | Self::Source(s) => Borrowed(s),
            Self::Break(s) => Borrowed(s),
            Self::Heading(h) => {
                if !h.ticked
                    || !(1..=6).contains(&h.level)
                    || heading::clean(&h.words).as_ref() != Ok(&h.words)
                {
                    return Err(ProofError::InvalidPlan);
                }
                Owned(heading::line(h.level, &h.words))
            }
        })
    }
}

fn break_count(s: &str) -> usize {
    let mut cr = false;
    let mut count = 0;
    for b in s.bytes() {
        if b == b'\r' || (b == b'\n' && !cr) {
            count += 1;
        }
        cr = b == b'\r';
    }
    count
}

pub(super) fn eol(dest: &Snapshot) -> &'static str {
    let body = dest.text.as_str();
    let first = dest.text.line_range(0).end;
    let rest = body.get(first..).unwrap_or_default();
    if rest.starts_with("\r\n") {
        "\r\n"
    } else if rest.starts_with('\r') {
        // A bare CR would merge with a following LF from an old, blank line in a mixed file.
        if body.contains('\n') { "\r\n" } else { "\r" }
    } else if body.ends_with('\r')
        || body
            .as_bytes()
            .windows(2)
            .any(|w| w.starts_with(b"\r") && w != b"\r\n")
    {
        // Conversely an added LF would merge with a preceding bare CR.
        "\r\n"
    } else {
        "\n"
    }
}

impl Plan {
    /// Composes and proves a destination's text. `None` means no part for it is ticked.
    /// `Some` with unchanged text means the ticked parts were all already there: the caller
    /// may count a verified unchanged destination as successful without rewriting it.
    /// An unsent number or a failed proof is an error, never an edit.
    pub fn compose_note(&self, note: usize) -> Result<Option<NoteEdit>, ProofError> {
        let dest = self.notes.get(note).ok_or(ProofError::UnknownNote)?;
        let parts: Vec<_> = self
            .parts
            .iter()
            .enumerate()
            .filter_map(|(i, p)| (p.ticked && p.note == Some(note)).then_some(i))
            .collect();
        if parts.is_empty() {
            return Ok(None);
        }
        let mut text = String::with_capacity(dest.doc.text.len_bytes());
        let mut heading_lines = Vec::new();
        let mut line = 1;
        self.walk_note(note, dest, |piece| {
            if matches!(piece, Piece::Heading(_)) {
                heading_lines.push(line);
            }
            let bytes = piece.bytes()?;
            line += break_count(&bytes);
            text.push_str(&bytes);
            Ok(())
        })?;
        self.prove_note(note, &text)?;
        Ok(Some(NoteEdit {
            text,
            heading_lines,
            placed: PlacedParts {
                plan: Arc::clone(&self.receipt_id),
                note,
                parts,
                new: false,
            },
        }))
    }

    /// Checks a proposed destination text against the current ticks and snapshots.
    /// Removing the witnessed insertions must recover the old bytes exactly. At each
    /// insertion, each non-structural line must match its source line or a ticked heading
    /// regenerated from still-clean words and its level. Also refuses extra trailing bytes.
    pub fn prove_note(&self, note: usize, mut text: &str) -> Result<(), ProofError> {
        let dest = self.notes.get(note).ok_or(ProofError::UnknownNote)?;
        self.walk_note(note, dest, |piece| consume(&mut text, &piece.bytes()?))?;
        finish(text)
    }

    fn blocks(&self, note: usize, dest: &Destination) -> Result<Vec<Block<'_>>, ProofError> {
        let mut blocks = Vec::<Block>::new();
        for p in self
            .parts
            .iter()
            .filter(|p| p.ticked && p.note == Some(note) && !p.duplicate())
        {
            if !p.can_tick() || dest.blocked(p.under).is_some() {
                return Err(ProofError::InvalidPlan);
            }
            let heading = if let Some(i) = p.heading {
                let h = self
                    .headings
                    .get(i)
                    .and_then(Option::as_ref)
                    .ok_or(ProofError::InvalidPlan)?;
                if h.note != note || h.under != p.under || h.level != dest.level(p.under) {
                    return Err(ProofError::InvalidPlan);
                }
                h.ticked.then_some((i, h))
            } else {
                None
            };
            if let Some((id, _)) = heading
                && let Some(block) = blocks
                    .iter_mut()
                    .find(|b| b.heading.is_some_and(|(i, _)| i == id))
            {
                block.parts.push(p);
            } else {
                blocks.push(Block {
                    at: dest.at(p.under),
                    parent_level: p
                        .under
                        .and_then(|i| dest.existing(i))
                        .map_or(0, |h| h.level),
                    heading,
                    parts: vec![p],
                });
            }
        }
        // Original byte positions first. At a common end, do plain parts first, in source
        // order, then close the deepest groups first. Equal-level groups keep source order.
        blocks.sort_by_key(|b| (b.at, b.heading.map(|_| Reverse(b.parent_level))));
        Ok(blocks)
    }

    fn walk_note(
        &self,
        note: usize,
        dest: &Destination,
        mut visit: impl FnMut(Piece<'_>) -> Result<(), ProofError>,
    ) -> Result<(), ProofError> {
        let body = dest.doc.text.as_str();
        let blocks = self.blocks(note, dest)?;
        visit(Piece::Old(dest.doc.bom))?;
        if blocks.is_empty() {
            return visit(Piece::Old(body));
        }
        let eol = eol(&dest.doc);
        let mut last = 0;
        for (i, block) in blocks.iter().enumerate() {
            let at = dest.doc.text.line_start(block.at);
            let next = blocks.get(i + 1);
            let same_before = i > 0 && last == at;
            let same_after = next.is_some_and(|b| b.at == block.at);
            visit(Piece::Old(
                body.get(last..at).ok_or(ProofError::InvalidPlan)?,
            ))?;
            if !same_before && let Some(prev) = block.at.checked_sub(1) {
                let range = dest.doc.text.line_range_with_break(prev);
                if range.end == dest.doc.text.line_range(prev).end {
                    visit(Piece::Break(eol))?; // The old last line had no break.
                }
                if !dest.doc.is_blank(prev) {
                    visit(Piece::Break(eol))?;
                }
            }
            if let Some((_, heading)) = block.heading {
                visit(Piece::Heading(heading))?;
                visit(Piece::Break(eol))?;
                visit(Piece::Break(eol))?;
            }
            for (j, p) in block.parts.iter().enumerate() {
                if p.range.is_empty() || p.range.end > self.source.total() {
                    return Err(ProofError::InvalidPlan);
                }
                if j > 0 {
                    visit(Piece::Break(eol))?;
                    visit(Piece::Break(eol))?;
                }
                for (k, line) in p.range.clone().enumerate() {
                    if k > 0 {
                        visit(Piece::Break(eol))?;
                    }
                    visit(Piece::Source(
                        self.source.line(line).ok_or(ProofError::InvalidPlan)?,
                    ))?;
                }
            }
            let text_follows = at < body.len();
            if same_after || (text_follows && !dest.doc.is_blank(block.at)) {
                visit(Piece::Break(eol))?;
                visit(Piece::Break(eol))?;
            } else if text_follows || body.ends_with(['\r', '\n']) {
                visit(Piece::Break(eol))?;
            }
            last = at;
        }
        visit(Piece::Old(body.get(last..).ok_or(ProofError::InvalidPlan)?))
    }

    /// Composes and proves source removals for the parts in the supplied receipts, ignoring
    /// current ticks and leaving marked parts in place. Pass receipts for successful writes only (including verified unchanged
    /// destinations, and new notes that were made). `remove == false` or no placed part gives
    /// `None`: do not write the source.
    pub fn compose_source(
        &self,
        remove: bool,
        written: &[PlacedParts],
    ) -> Result<Option<String>, ProofError> {
        if !remove {
            return Ok(None);
        }
        let Some(keep) = self.source_slices(written)? else {
            return Ok(None);
        };
        let mut text = String::from(self.source.bom);
        for s in keep {
            text.push_str(s);
        }
        self.prove_source(written, &text)?;
        Ok(Some(text))
    }

    /// Checks that the source has only its original lines, in order, minus approved removals
    /// in the receipts and excess blank lines at their joins or at a newly exposed end.
    /// The keep mark excludes a part from removal even with a valid destination receipt.
    /// If the old last line lacked a break, the new last line also lacks one: the separator
    /// at the new end is not part of a kept line's text.
    pub fn prove_source(&self, written: &[PlacedParts], mut text: &str) -> Result<(), ProofError> {
        consume(&mut text, self.source.bom)?;
        if let Some(keep) = self.source_slices(written)? {
            for s in keep {
                consume(&mut text, s)?;
            }
        } else {
            consume(&mut text, self.source.text.as_str())?;
        }
        finish(text)
    }

    fn source_slices(&self, written: &[PlacedParts]) -> Result<Option<Vec<&str>>, ProofError> {
        if written.is_empty() {
            return Ok(None);
        }
        let mut placed = vec![None; self.notes.len()];
        let mut placed_new = vec![None; self.new.rows()];
        let mut filed = vec![false; self.parts.len()];
        for receipt in written {
            if !Arc::ptr_eq(&receipt.plan, &self.receipt_id) {
                return Err(ProofError::InvalidReceipt);
            }
            let note = if receipt.new {
                placed_new.get_mut(receipt.note)
            } else {
                placed.get_mut(receipt.note)
            }
            .ok_or(ProofError::InvalidReceipt)?;
            if let Some(previous) = *note {
                if previous != receipt.parts.as_slice() {
                    return Err(ProofError::InvalidReceipt);
                }
                continue;
            }
            *note = Some(receipt.parts.as_slice());
            for &i in &receipt.parts {
                let part = self.parts.get(i).ok_or(ProofError::InvalidReceipt)?;
                let owned = if receipt.new {
                    part.note.is_none() && part.new_note == Some(receipt.note)
                } else {
                    part.note == Some(receipt.note)
                };
                if !owned {
                    return Err(ProofError::InvalidReceipt);
                }
                *filed.get_mut(i).ok_or(ProofError::InvalidReceipt)? = !part.keep_in_source();
            }
        }
        if !filed.contains(&true) {
            return Ok(None);
        }
        let cuts = self
            .parts
            .iter()
            .zip(filed)
            .filter_map(|(p, filed)| filed.then_some(&p.range));
        let mut keep = Vec::<Range<usize>>::new();
        let mut previous = 0;
        let total = self.source.total();
        for cut in cuts {
            if cut.start < previous || cut.is_empty() || cut.end > total {
                return Err(ProofError::InvalidPlan);
            }
            keep.push(previous..cut.start);
            previous = cut.end;
        }
        keep.push(previous..total);

        // A blank run with a cut in its middle leaves just its first original blank line.
        // Other blank runs are kept exactly, including whitespace and mixed line breaks.
        let mut blanks = Vec::<usize>::new();
        let mut kept = Vec::<Range<usize>>::new();
        let flush = |blanks: &mut Vec<usize>, kept: &mut Vec<Range<usize>>| {
            if blanks
                .windows(2)
                .any(|w| matches!(w, [a, b] if a + 1 != *b))
            {
                blanks.truncate(1);
            }
            for line in blanks.drain(..) {
                retain_line(kept, line);
            }
        };
        for line in keep.into_iter().flatten() {
            if self.source.is_blank(line) {
                blanks.push(line);
            } else {
                flush(&mut blanks, &mut kept);
                retain_line(&mut kept, line);
            }
        }
        // A cut of the last non-blank paragraph exposes the old separator at the end.
        // It is no longer between paragraphs, so keep the original final-break style
        // but none of these trailing blank lines.
        if !(previous..total).all(|i| self.source.is_blank(i)) {
            flush(&mut blanks, &mut kept);
        }
        let body = self.source.text.as_str();
        let mut slices = Vec::with_capacity(kept.len());
        for r in kept {
            let bytes = self.source.text.line_start(r.start)..self.source.text.line_start(r.end);
            slices.push(body.get(bytes).ok_or(ProofError::InvalidPlan)?);
        }
        if !body.ends_with(['\r', '\n']) {
            while let Some(tail) = slices.last_mut() {
                *tail = tail.trim_end_matches(['\r', '\n']);
                if !tail.is_empty() {
                    break;
                }
                slices.pop();
            }
        }
        Ok(Some(slices))
    }
}

fn retain_line(ranges: &mut Vec<Range<usize>>, line: usize) {
    if let Some(run) = ranges.last_mut()
        && run.end == line
    {
        run.end += 1;
    } else {
        ranges.push(line..line + 1);
    }
}

pub(super) fn consume(text: &mut &str, bytes: &str) -> Result<(), ProofError> {
    *text = text.strip_prefix(bytes).ok_or(ProofError::DifferentText)?;
    Ok(())
}

pub(super) fn finish(text: &str) -> Result<(), ProofError> {
    if text.is_empty() {
        Ok(())
    } else {
        Err(ProofError::DifferentText)
    }
}

//! What the model sees. Filenames are labels, not paths or file identities.

use std::fmt::Write as _;

use super::{MAX_NOTES, Note, Snapshot, is_blank};
use crate::split::answer;

/// A single prompt to send with [`super::SYSTEM`]. The size limit applies to `prompt`, as it does
/// for the split; the fixed system message is separate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    /// The literal prompt, also suitable for showing what is sent.
    pub prompt: String,
    /// Every destination was reduced to headings (no paragraph starts were sent).
    pub headings_only: bool,
    /// Notes past the first [`MAX_NOTES`]; these get no number in the prompt.
    pub omitted_notes: usize,
}

/// The least a request or retry can send does not fit in one prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooLong {
    /// The bytes required for the headings-only prompt (including numbering and instruction),
    /// or for the retry with its fault explanation.
    pub needed: usize,
    /// The byte limit on the prompt ([`answer::OUTLINE_MAX`]).
    pub limit: usize,
}

/// Builds one request from the eligible source and destinations, in the caller's order.
/// Numbers start at zero for notes and one for lines. Blank source lines are omitted, not
/// renumbered. The split's outline selects the destination paragraphs; heading lines are
/// sent whole. If the combined prompt does not fit, drop paragraph starts from **all**
/// destinations and try once more. The caller selects eligible files and applies its
/// per-file rewrite limit before calling; this function never divides the group into batches.
pub fn request(
    instruction: &str,
    source: Note<'_>,
    notes: &[Note<'_>],
) -> Result<Request, TooLong> {
    let source_doc = Snapshot::new(source.text);
    let omitted_notes = notes.len().saturating_sub(MAX_NOTES);
    let notes: Vec<_> = notes
        .iter()
        .take(MAX_NOTES)
        .map(|note| {
            let doc = Snapshot::new(note.text);
            let (_, headings) = answer::outside_fences(&doc.text, note.headings);
            (note.name, doc, headings)
        })
        .collect();

    for headings_only in [false, true] {
        let mut out = Bounded::default();
        let _ = writeln!(
            out,
            "<instruction>{}</instruction>\n<source name=\"{}\" lines=\"{}\">",
            instruction.trim(),
            filename(source.name),
            source_doc.total()
        );
        for i in 0..source_doc.total() {
            if let Some(body) = source_doc.line(i).filter(|body| !is_blank(body)) {
                let _ = writeln!(out, "{} {body}", i + 1);
            }
        }
        let _ = writeln!(out, "</source>");
        if headings_only {
            let _ = writeln!(out, "Only destination headings are shown.");
        }
        for (number, (name, doc, heads)) in notes.iter().enumerate() {
            if !headings_only && out.over() {
                break;
            }
            let _ = writeln!(
                out,
                "<note number=\"{number}\" name=\"{}\" lines=\"{}\">",
                filename(name),
                doc.total()
            );
            if headings_only {
                for head in heads {
                    if let Some(body) = doc.line(head.line) {
                        let _ = writeln!(out, "{} {body}", head.line + 1);
                    }
                }
            } else {
                let Ok(outline) = answer::outline(&doc.text, heads, answer::OUTLINE_MAX) else {
                    out.abort_full();
                    break;
                };
                if outline.headings_only {
                    out.abort_full();
                    break;
                }
                // The split caps its own heading entries at 200 bytes. Keep its byte cap on
                // paragraph starts, but give this contract the whole original heading line.
                for entry in outline.text.lines() {
                    let heading = entry
                        .split_once(' ')
                        .and_then(|(n, _)| n.parse::<usize>().ok())
                        .and_then(|n| n.checked_sub(1))
                        .filter(|i| heads.binary_search_by_key(i, |h| h.line).is_ok());
                    if let Some((i, body)) = heading.and_then(|i| Some((i, doc.line(i)?))) {
                        let _ = writeln!(out, "{} {body}", i + 1);
                    } else {
                        let _ = writeln!(out, "{entry}");
                    }
                }
            }
            let _ = writeln!(out, "</note>");
        }
        if !out.over() {
            return Ok(Request {
                prompt: out.text,
                headings_only,
                omitted_notes,
            });
        }
        if headings_only {
            return Err(TooLong {
                needed: out.bytes,
                limit: answer::OUTLINE_MAX,
            });
        }
    }
    // Both passes above return once headings alone have been considered.
    Err(TooLong {
        needed: answer::OUTLINE_MAX.saturating_add(1),
        limit: answer::OUTLINE_MAX,
    })
}

fn filename(name: &str) -> String {
    let leaf = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let leaf = match leaf.as_bytes() {
        [drive, b':', ..] if drive.is_ascii_alphabetic() => leaf.get(2..).unwrap_or_default(),
        _ => leaf,
    };
    leaf.chars()
        .map(|c| {
            if matches!(c, '"' | '<' | '>') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect()
}

// Count the exact size even if it will not fit, but never hold an oversized prompt in memory.
#[derive(Default)]
struct Bounded {
    text: String,
    bytes: usize,
}

impl Bounded {
    fn over(&self) -> bool {
        self.bytes > answer::OUTLINE_MAX
    }

    fn abort_full(&mut self) {
        self.bytes = answer::OUTLINE_MAX.saturating_add(1);
    }
}

impl std::fmt::Write for Bounded {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        self.bytes = self.bytes.saturating_add(s.len());
        if !self.over() {
            self.text.push_str(s);
        }
        Ok(())
    }
}

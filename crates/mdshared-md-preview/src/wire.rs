//! The requests and answers, and how they go over a pipe.
//!
//! Each message is a kind (u32), a length (u32) and that many bytes, little-endian. The
//! server writes [`MAGIC`] first, so an editor that started an mdview too old to know the
//! preview server (which would open a window instead) can tell and stop it.

use std::io::{self, Read, Write};
use std::path::PathBuf;

/// The server's first line: the protocol's name and version.
pub const MAGIC: &[u8; 12] = b"MDVPREVIEW7\n";

/// The widest and tallest pane a server draws, in device pixels: the largest frame a message
/// carries. A larger [`Request::View`] is drawn at this size.
pub const MAX_SIDE: u32 = 8192;

const FRAME_PREFIX_BYTES: usize = 12 * 4;
const EMPTY_TRAILER_BYTES: usize = 6 * 4;
// The selection count, clipboard lengths, task, gap and complete block reply.
const EXTRA_TRAILER_BYTES: usize = 4 + 8 + 8 + 4 + 20;
pub(crate) const MAX_FRAME_BYTES: usize = MAX_SIDE as usize * MAX_SIDE as usize * 4;
pub(crate) const LEGACY_MAX_MESSAGE: usize = MAX_FRAME_BYTES + 64;

/// The largest message body either side accepts, including a full 8K frame and
/// its fixed metadata. Variable-length answers use the space left in that body.
pub const MAX_MESSAGE: usize =
    MAX_FRAME_BYTES + FRAME_PREFIX_BYTES + EMPTY_TRAILER_BYTES + EXTRA_TRAILER_BYTES;

#[cfg(feature = "server")]
pub(crate) const LEGACY_FRAME_BYTES: usize =
    LEGACY_MAX_MESSAGE - FRAME_PREFIX_BYTES - EMPTY_TRAILER_BYTES - EXTRA_TRAILER_BYTES;

/// What the editor asks for. A server applies everything that is waiting and then draws once.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// The document's text, and the folder relative images are read from.
    Text {
        text: String,
        base_dir: Option<PathBuf>,
    },
    /// The pane: its size in device pixels, the device scale and the theme. Repeat the
    /// exact request to get one whole reply when the last frame could not be applied.
    View {
        width: u32,
        height: u32,
        scale: f32,
        dark: bool,
    },
    /// The caret is on source line `line` (from 1), byte `column` of it (from 0): the page
    /// shows it, moving only when it is not in view already.
    Follow { line: u32, column: u32 },
    /// The pointer's wheel: move the page `by` device pixels (down when positive).
    Scroll { by: f32 },
    /// The editor scrolled: source line `line` (from 1; the fraction is how far down that line
    /// the editor's top is) goes to the pane's top. Synced scrolling, the editor leading.
    /// `tail` to `end` are the editor's last screen of scrolling, as tops in the same units
    /// (`end` is its top when scrolled to the bottom): over it the page moves on to its own
    /// bottom, so the two reach their ends together.
    Align { line: f32, tail: f32, end: f32 },
    /// The main button went down over the page at `x, y` (device pixels from the pane's top
    /// left): a selection starts there. `clicks` is 1, 2 for a word, 3 or more for the block.
    Press { x: f32, y: f32, clicks: u32 },
    /// The pointer moved with the button down: the selection goes to `x, y`.
    Drag { x: f32, y: f32 },
    /// The button came up: a click that did not move clears the selection, a drag keeps it.
    Release,
    /// Selects the whole page.
    SelectAll,
    /// Clears the selection.
    Unselect,
    /// Asks for the selection's text: the next update carries it in [`Update::copied`].
    Copy,
    /// The pointer rests at `x, y` (device pixels from the pane's top left), no button down:
    /// the next update carries the cursor for that place in [`Update::pointer`].
    Hover { x: f32, y: f32 },
    /// The editor shows source lines `first` to `last` (from 1, both included) itself, in a
    /// box `height` device pixels tall: the top-level blocks starting on them are left out of
    /// the page and room is kept for the box ([`Update::gap_y`] says where). `None` puts them back.
    Gap { gap: Option<(u32, u32, f32)> },
    /// Asks which top-level block is at `x, y` (device pixels from the pane's top left): the
    /// next update carries its source lines in [`Update::block`].
    BlockAt { x: f32, y: f32 },
    /// Asks which top-level block holds source line `line` (from 1): the last one starting on
    /// it or before. The next update carries it in [`Update::block`], with no `at`.
    BlockOfLine { line: u32 },
    /// Forget the line last followed: the page no longer goes back to it on a new text or a
    /// new size (an editor drawing its own box on the page, which the reader scrolls).
    Unfollow,
    /// Stop: the server ends.
    Quit,
    /// Opt-in, off until sent: with `cap`, a picture inside a list item is drawn at most 400
    /// logical px wide (`DocumentRenderer::set_list_picture_cap`); with `open`, a click on a
    /// picture (a press and a release that did not move) answers it whole in
    /// [`Update::picture`], and the pointer over an available picture is [`Pointer::Hand`].
    /// Sending this request also opts into settled preview geometry. An older server skips it.
    Pictures { cap: bool, open: bool },
}

/// One drawn frame: what changed since the last one.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Update {
    pub width: u32,
    pub height: u32,
    /// The page row at the top of the pane, and the page's height (device pixels).
    pub top: f32,
    pub total: f32,
    /// Row `r` of this frame was row `r + shift` of the last one (the page moved up `shift`
    /// rows: positive when it was scrolled down).
    pub shift: i32,
    /// The rows that are new, `(first, count)`; `None` is the whole frame.
    pub band: Option<(u32, u32)>,
    /// The new rows' pixels, `width * 4` bytes a row, as `Bitmap` keeps them.
    pub pixels: Vec<u8>,
    /// How long the server took to draw it, in microseconds.
    pub micros: u32,
    /// How many requests this answers: everything that was waiting when it was drawn.
    pub answers: u32,
    /// The source line (from 1, with a fraction) at the pane's top: where the editor goes when
    /// the page leads synced scrolling. The inverse of [`Request::Align`].
    pub line: f32,
    /// The selection, when it changed: its rectangles `[x, y, w, h]` in page pixels (`y` from
    /// the page's top, so the editor places them with `top`); empty when nothing is selected.
    /// `None`: as the last update left it.
    pub selection: Option<Vec<[f32; 4]>>,
    /// The answer to [`Request::Copy`]: the selected text, as mdview copies it.
    pub copied: Option<Copied>,
    /// A click on a task box: the byte offset of its mark (the space or `x` between the
    /// brackets) in the last [`Request::Text`], and whether the click checks it. The page does not
    /// change: the editor changes its text, which comes back as a new text.
    pub task: Option<(u32, bool)>,
    /// The answer to [`Request::Hover`]: the cursor for the place the pointer rests on.
    pub pointer: Option<Pointer>,
    /// The page row (device pixels from the page's top) where the room for the editor's box
    /// starts, while a [`Request::Gap`] is set and that row is known.
    pub gap_y: Option<f32>,
    /// The answer to [`Request::BlockAt`] or [`Request::BlockOfLine`]: `Some(None)` when no
    /// block is there.
    pub block: Option<Option<BlockLines>>,
    /// The last single click in the batch, while [`Request::Pictures`] asks for it, gives
    /// the picture whole if there is one. New text or turning picture opening off clears it.
    pub picture: Option<Picture>,
}

/// A picture the reader clicked, whole: its full size, decoded, whatever box the page drew it
/// in. The answer to a click while [`Request::Pictures`] has `open`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    /// `width * height * 4` bytes of straight (not premultiplied) RGBA, top down, as
    /// `Painter::image` takes them.
    pub rgba: Vec<u8>,
    /// The list-picture cap drew it smaller than it would otherwise be drawn.
    pub capped: bool,
}

impl Picture {
    /// Whether the pixels are exactly `width * height * 4` bytes and neither side is zero.
    pub fn is_whole(&self) -> bool {
        Self::has_whole_pixels(self.width, self.height, self.rgba.len())
    }

    /// Checks dimensions against the byte count while the caller still borrows the pixels.
    pub(crate) fn has_whole_pixels(width: u32, height: u32, bytes: usize) -> bool {
        width > 0
            && height > 0
            && (width as usize)
                .checked_mul(height as usize)
                .and_then(|n| n.checked_mul(4))
                == Some(bytes)
    }
}

/// A top-level block's source lines, the answer to [`Request::BlockAt`] and
/// [`Request::BlockOfLine`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockLines {
    /// Its first line and the line the next top-level block starts on (`None` for the last),
    /// from 1.
    pub first: u32,
    pub next: Option<u32>,
    /// For [`Request::BlockAt`]: where the point is in the block, as fractions from 0 to 1 of
    /// its height and of the page's text column, so the editor can put the caret near it.
    pub at: Option<(f32, f32)>,
}

/// The cursor over a place on the page. A hand marks a task box or a picture that can open
/// ([`Request::Pictures`] with `open` set). Text gets the text cursor and other places get the arrow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pointer {
    Arrow,
    Text,
    Hand,
}

/// The selection for the clipboard: its text, and the same as an HTML fragment (empty when
/// there is none), as mdview puts both there.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Copied {
    pub text: String,
    pub html: String,
}

impl Update {
    /// An answer that changes nothing on screen: the requests it answers moved nothing.
    pub fn ack(answers: u32) -> Update {
        Update {
            band: Some((0, 0)),
            answers,
            ..Update::default()
        }
    }

    /// Whether this is an [`ack`](Self::ack).
    pub fn is_ack(&self) -> bool {
        self.band == Some((0, 0)) && self.shift == 0 && self.pixels.is_empty()
    }

    /// The source line to sync after successfully applying this frame. An acknowledgement
    /// or an empty frame that clears the preview leaves the source position alone.
    pub fn page_line(&self) -> Option<f32> {
        (self.width != 0 && self.height != 0 && !self.is_ack()).then_some(self.line)
    }

    /// Applies the update to the editor's copy of the frame, `width * height * 4` bytes; a copy
    /// of another size is replaced by a whole frame. False when the frame cannot be applied
    /// or its storage cannot be reserved. A failed frame update blanks the old pixels in
    /// place. Skip acknowledgements before applying updates.
    pub fn apply(&self, frame: &mut Vec<u8>, size: &mut (u32, u32)) -> bool {
        let applied = self.apply_copy(frame, size);
        if !applied && !self.is_ack() {
            frame.fill(0);
        }
        applied
    }

    /// Takes ownership of a received update. Whole frames move their validated pixel buffer
    /// into the display without allocating. Bands update an existing display in place and
    /// acknowledgements leave it alone. False clears the display and sets the size to zero.
    pub fn apply_owned(self, frame: &mut Vec<u8>, size: &mut (u32, u32)) -> bool {
        if self.is_ack() {
            return true;
        }
        let applied = if self.band.is_some() {
            self.apply_copy(frame, size)
        } else if self.checked_frame().is_some() {
            *size = (self.width, self.height);
            *frame = self.pixels;
            true
        } else {
            false
        };
        if !applied {
            *size = (0, 0);
            *frame = Vec::new();
        }
        applied
    }

    fn checked_frame(&self) -> Option<(usize, usize)> {
        frame_bytes(
            self.width,
            self.height,
            self.shift,
            self.band,
            self.pixels.len(),
        )
    }

    fn apply_copy(&self, frame: &mut Vec<u8>, size: &mut (u32, u32)) -> bool {
        let Some((row, bytes)) = self.checked_frame() else {
            return false;
        };
        match self.band {
            None => {
                if frame.capacity() < bytes
                    && reserve(frame, bytes - frame.len(), ReceiveBuffer::Display).is_err()
                {
                    return false;
                }
                frame.clear();
                frame.extend_from_slice(&self.pixels);
                *size = (self.width, self.height);
                true
            }
            Some((first, count)) => {
                if *size != (self.width, self.height) || frame.len() != bytes {
                    return false;
                }
                let shift = self.shift;
                if shift != 0 {
                    let by = shift.unsigned_abs() as usize * row;
                    if shift > 0 {
                        frame.copy_within(by.., 0);
                    } else {
                        let n = frame.len();
                        frame.copy_within(0..n - by, by);
                    }
                }
                let (first, count) = (first as usize, count as usize);
                frame[first * row..(first + count) * row].copy_from_slice(&self.pixels);
                true
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReceiveBuffer {
    Message,
    Frame,
    Picture,
    Display,
    Selection,
    Text,
}

fn reserve<T>(buffer: &mut Vec<T>, count: usize, _kind: ReceiveBuffer) -> io::Result<()> {
    #[cfg(test)]
    let count = if FAIL_RESERVE.get() == Some(_kind) {
        usize::MAX
    } else {
        count
    };
    buffer
        .try_reserve_exact(count)
        .map_err(|_| io::ErrorKind::OutOfMemory.into())
}

#[cfg(test)]
thread_local! {
    static FAIL_RESERVE: std::cell::Cell<Option<ReceiveBuffer>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
pub(crate) fn without_reservation<T>(kind: ReceiveBuffer, operation: impl FnOnce() -> T) -> T {
    FAIL_RESERVE.set(Some(kind));
    let result = operation();
    FAIL_RESERVE.set(None);
    result
}

fn copy_received(bytes: &[u8], kind: ReceiveBuffer) -> io::Result<Vec<u8>> {
    let mut copy = Vec::new();
    reserve(&mut copy, bytes.len(), kind)?;
    copy.extend_from_slice(bytes);
    Ok(copy)
}

fn frame_bytes(
    width: u32,
    height: u32,
    shift: i32,
    band: Option<(u32, u32)>,
    pixels: usize,
) -> Option<(usize, usize)> {
    if width > MAX_SIDE || height > MAX_SIDE || shift.unsigned_abs() > height {
        return None;
    }
    let row = (width as usize).checked_mul(4)?;
    let bytes = row.checked_mul(height as usize)?;
    let expected = if let Some((first, count)) = band {
        if first.checked_add(count)? > height {
            return None;
        }
        row.checked_mul(count as usize)?
    } else {
        bytes
    };
    (pixels == expected).then_some((row, bytes))
}

const TEXT: u32 = 1;
const VIEW: u32 = 2;
const FOLLOW: u32 = 3;
const SCROLL: u32 = 4;
const QUIT: u32 = 5;
const ALIGN: u32 = 6;
const PRESS: u32 = 7;
const DRAG: u32 = 8;
const RELEASE: u32 = 9;
const SELECT_ALL: u32 = 10;
const UNSELECT: u32 = 11;
const COPY: u32 = 12;
const HOVER: u32 = 13;
const GAP: u32 = 14;
const BLOCK_AT: u32 = 15;
const BLOCK_OF_LINE: u32 = 17;
const UNFOLLOW: u32 = 18;
const PICTURES: u32 = 19;
const FULL_FRAMES: u32 = 20;
const UPDATE: u32 = 16;

fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn put_bytes(out: &mut Vec<u8>, b: &[u8]) {
    put_u32(out, b.len() as u32);
    out.extend_from_slice(b);
}

/// Reads a message's fields in order; any shortfall is an error.
struct Fields<'a>(&'a [u8]);

impl Fields<'_> {
    fn u32(&mut self) -> io::Result<u32> {
        let (head, rest) = self.0.split_at_checked(4).ok_or_else(short)?;
        self.0 = rest;
        Ok(u32::from_le_bytes(head.try_into().expect("four bytes")))
    }

    fn f32(&mut self) -> io::Result<f32> {
        self.u32().map(f32::from_bits)
    }

    fn bytes(&mut self) -> io::Result<&[u8]> {
        let n = self.u32()? as usize;
        let (head, rest) = self.0.split_at_checked(n).ok_or_else(short)?;
        self.0 = rest;
        Ok(head)
    }

    /// A count of records of `each` bytes that follow: refused when the message has not that
    /// many bytes left, so nothing is set aside for records that are not there (audit 4, E10: a
    /// count of 16 million rectangles set aside 268 MB before the first was read).
    fn count(&mut self, each: usize) -> io::Result<usize> {
        let n = self.u32()? as usize;
        if n > self.0.len() / each.max(1) {
            return Err(short());
        }
        Ok(n)
    }

    fn string(&mut self) -> io::Result<String> {
        String::from_utf8(copy_received(self.bytes()?, ReceiveBuffer::Text)?)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "text is not UTF-8"))
    }
}

fn short() -> io::Error {
    io::Error::new(io::ErrorKind::UnexpectedEof, "message too short")
}

fn frame(kind: u32, body: &[u8], w: &mut impl Write) -> io::Result<()> {
    if body.len() > LEGACY_MAX_MESSAGE {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    write_header(w, kind, body.len())?;
    w.write_all(body)?;
    w.flush()
}

/// Advertises that this pipe reader accepts the larger [`MAX_MESSAGE`] for updates.
/// Send this once before ordinary requests. Earlier version 7 servers skip the message.
/// It does not count as a request and the server sends no acknowledgement for it.
pub fn advertise_full_frames(w: &mut impl Write) -> io::Result<()> {
    frame(FULL_FRAMES, &[], w)
}

fn write_header(w: &mut impl Write, kind: u32, len: usize) -> io::Result<()> {
    if len > MAX_MESSAGE {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let len = u32::try_from(len).map_err(|_| io::ErrorKind::InvalidInput)?;
    w.write_all([kind, len].map(u32::to_le_bytes).as_flattened())
}

/// Reads one message: its kind and body. `None` at the end of the stream.
fn read_message(r: &mut impl Read) -> io::Result<Option<(u32, Vec<u8>)>> {
    let mut head = [0u8; 8];
    match r.read_exact(&mut head) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let kind = u32::from_le_bytes(head[..4].try_into().expect("four"));
    let len = u32::from_le_bytes(head[4..].try_into().expect("four")) as usize;
    if len > MAX_MESSAGE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "message too long",
        ));
    }
    let mut body = Vec::new();
    reserve(&mut body, len, ReceiveBuffer::Message)?;
    body.resize(len, 0);
    r.read_exact(&mut body)?;
    Ok(Some((kind, body)))
}

pub fn write_request(w: &mut impl Write, req: &Request) -> io::Result<()> {
    let mut b = Vec::new();
    let kind = match req {
        Request::Text { text, base_dir } => {
            put_bytes(&mut b, text.as_bytes());
            let dir = base_dir
                .as_ref()
                .map(|d| d.to_string_lossy().into_owned())
                .unwrap_or_default();
            put_bytes(&mut b, dir.as_bytes());
            TEXT
        }
        Request::View {
            width,
            height,
            scale,
            dark,
        } => {
            put_u32(&mut b, *width);
            put_u32(&mut b, *height);
            put_u32(&mut b, scale.to_bits());
            put_u32(&mut b, *dark as u32);
            VIEW
        }
        Request::Follow { line, column } => {
            put_u32(&mut b, *line);
            put_u32(&mut b, *column);
            FOLLOW
        }
        Request::Scroll { by } => {
            put_u32(&mut b, by.to_bits());
            SCROLL
        }
        Request::Align { line, tail, end } => {
            put_u32(&mut b, line.to_bits());
            put_u32(&mut b, tail.to_bits());
            put_u32(&mut b, end.to_bits());
            ALIGN
        }
        Request::Press { x, y, clicks } => {
            put_u32(&mut b, x.to_bits());
            put_u32(&mut b, y.to_bits());
            put_u32(&mut b, *clicks);
            PRESS
        }
        Request::Drag { x, y } => {
            put_u32(&mut b, x.to_bits());
            put_u32(&mut b, y.to_bits());
            DRAG
        }
        Request::Release => RELEASE,
        Request::SelectAll => SELECT_ALL,
        Request::Unselect => UNSELECT,
        Request::Copy => COPY,
        Request::Hover { x, y } => {
            put_u32(&mut b, x.to_bits());
            put_u32(&mut b, y.to_bits());
            HOVER
        }
        Request::Gap { gap } => {
            let (has, (first, last, height)) = gap.map_or((0, (0, 0, 0.0)), |g| (1, g));
            put_u32(&mut b, has);
            put_u32(&mut b, first);
            put_u32(&mut b, last);
            put_u32(&mut b, height.to_bits());
            GAP
        }
        Request::BlockAt { x, y } => {
            put_u32(&mut b, x.to_bits());
            put_u32(&mut b, y.to_bits());
            BLOCK_AT
        }
        Request::BlockOfLine { line } => {
            put_u32(&mut b, *line);
            BLOCK_OF_LINE
        }
        Request::Unfollow => UNFOLLOW,
        Request::Quit => QUIT,
        Request::Pictures { cap, open } => {
            put_u32(&mut b, *cap as u32);
            put_u32(&mut b, *open as u32);
            PICTURES
        }
    };
    frame(kind, &b, w)
}

/// Reads one request; `None` at the end of the stream. An unknown kind is skipped as `None`
/// would end the server, so it is read past instead.
pub fn read_request(r: &mut impl Read) -> io::Result<Option<Request>> {
    read_request_with_capability(r, || {})
}

pub(crate) fn read_request_with_capability(
    r: &mut impl Read,
    mut full_frames: impl FnMut(),
) -> io::Result<Option<Request>> {
    loop {
        let Some((kind, body)) = read_message(r)? else {
            return Ok(None);
        };
        let mut f = Fields(&body);
        let req = match kind {
            TEXT => {
                let text = f.string()?;
                let dir = f.string()?;
                Request::Text {
                    text,
                    base_dir: (!dir.is_empty()).then(|| PathBuf::from(dir)),
                }
            }
            VIEW => Request::View {
                width: f.u32()?,
                height: f.u32()?,
                scale: f.f32()?,
                dark: f.u32()? != 0,
            },
            FOLLOW => Request::Follow {
                line: f.u32()?,
                column: f.u32()?,
            },
            SCROLL => Request::Scroll { by: f.f32()? },
            ALIGN => Request::Align {
                line: f.f32()?,
                tail: f.f32()?,
                end: f.f32()?,
            },
            PRESS => Request::Press {
                x: f.f32()?,
                y: f.f32()?,
                clicks: f.u32()?,
            },
            DRAG => Request::Drag {
                x: f.f32()?,
                y: f.f32()?,
            },
            RELEASE => Request::Release,
            SELECT_ALL => Request::SelectAll,
            UNSELECT => Request::Unselect,
            COPY => Request::Copy,
            HOVER => Request::Hover {
                x: f.f32()?,
                y: f.f32()?,
            },
            GAP => {
                let has = f.u32()? != 0;
                let g = (f.u32()?, f.u32()?, f.f32()?);
                Request::Gap {
                    gap: has.then_some(g),
                }
            }
            BLOCK_AT => Request::BlockAt {
                x: f.f32()?,
                y: f.f32()?,
            },
            BLOCK_OF_LINE => Request::BlockOfLine { line: f.u32()? },
            UNFOLLOW => Request::Unfollow,
            QUIT => Request::Quit,
            PICTURES => Request::Pictures {
                cap: f.u32()? != 0,
                open: f.u32()? != 0,
            },
            FULL_FRAMES if body.is_empty() => {
                full_frames();
                continue;
            }
            _ => continue,
        };
        return Ok(Some(req));
    }
}

/// Writes an update for a reader that has not advertised a larger packet limit.
/// Selection and clipboard fields that need their own packet follow with zero answers
/// and the same gap position. If the clipboard formats together exceed one packet,
/// the reply carries plain text up to the last complete character that fits.
pub fn write_update(w: &mut impl Write, u: &Update) -> io::Result<()> {
    write_update_with_limit(w, u, LEGACY_MAX_MESSAGE)
}

pub(crate) fn write_update_with_limit(
    w: &mut impl Write,
    u: &Update,
    limit: usize,
) -> io::Result<()> {
    let invalid = io::ErrorKind::InvalidInput;
    let mut selection = if let Some(rects) = u.selection.as_deref() {
        let bytes = rects
            .len()
            .checked_mul(16)
            .and_then(|n| n.checked_add(4))
            .ok_or(invalid)?;
        Some((rects, bytes))
    } else {
        None
    };
    let follow_up_trailer = EMPTY_TRAILER_BYTES + 4 * usize::from(u.gap_y.is_some());
    let metadata_room = limit
        .checked_sub(FRAME_PREFIX_BYTES + follow_up_trailer)
        .ok_or(invalid)?;
    if selection
        .as_ref()
        .is_some_and(|(_, bytes)| *bytes > metadata_room)
    {
        return Err(invalid.into());
    }
    let mut copied = u.copied.as_ref().and_then(|c| {
        let room = metadata_room.checked_sub(8)?;
        match c.text.len().checked_add(c.html.len()) {
            Some(bytes) if bytes <= room => Some(((c.text.as_str(), c.html.as_str()), bytes + 8)),
            _ => {
                let end = c.text.floor_char_boundary(room);
                Some(((&c.text[..end], ""), end + 8))
            }
        }
    });

    let fixed_trailer = follow_up_trailer
        + 8 * usize::from(u.task.is_some())
        + u.block
            .flatten()
            .map_or(0, |block| 12 + 8 * usize::from(block.at.is_some()));
    let fixed = FRAME_PREFIX_BYTES
        .checked_add(u.pixels.len())
        .and_then(|size| size.checked_add(fixed_trailer))
        .ok_or(invalid)?;
    let mut room = limit.checked_sub(fixed).ok_or(invalid)?;
    write_update_packet(
        w,
        u,
        fixed_trailer,
        take_fitting(&mut selection, &mut room),
        take_fitting(&mut copied, &mut room),
        limit,
    )?;
    let follow_up = Update {
        gap_y: u.gap_y,
        ..Update::ack(0)
    };
    while selection.is_some() || copied.is_some() {
        let mut room = metadata_room;
        write_update_packet(
            w,
            &follow_up,
            follow_up_trailer,
            take_fitting(&mut selection, &mut room),
            take_fitting(&mut copied, &mut room),
            limit,
        )?;
    }
    Ok(())
}

fn take_fitting<T>(field: &mut Option<(T, usize)>, room: &mut usize) -> Option<(T, usize)> {
    *room = room.checked_sub(field.as_ref()?.1)?;
    field.take()
}

fn write_update_packet(
    w: &mut impl Write,
    u: &Update,
    fixed_trailer: usize,
    selection: Option<(&[[f32; 4]], usize)>,
    copied: Option<((&str, &str), usize)>,
    limit: usize,
) -> io::Result<()> {
    let (has, first, count) = u.band.map_or((0, 0, 0), |(a, n)| (1, a, n));
    let pixels = u32::try_from(u.pixels.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
    let prefix = [
        u.width,
        u.height,
        u.top.to_bits(),
        u.total.to_bits(),
        u.shift as u32,
        has,
        first,
        count,
        u.micros,
        u.answers,
        u.line.to_bits(),
        pixels,
    ]
    .map(u32::to_le_bytes);
    let prefix = prefix.as_flattened();
    let selection_bytes = selection.map_or(0, |(_, bytes)| bytes);
    let mut b = Vec::new();
    b.try_reserve_exact(fixed_trailer + selection_bytes)
        .map_err(|_| io::ErrorKind::OutOfMemory)?;
    match selection {
        None => put_u32(&mut b, 0),
        Some((rects, _)) => {
            put_u32(&mut b, 1);
            put_u32(&mut b, rects.len() as u32);
            for r in rects {
                for v in r {
                    put_u32(&mut b, v.to_bits());
                }
            }
        }
    }
    put_u32(&mut b, u32::from(copied.is_some()));
    let clipboard_start = b.len();
    match u.task {
        None => put_u32(&mut b, 0),
        Some((at, checked)) => {
            put_u32(&mut b, 1);
            put_u32(&mut b, at);
            put_u32(&mut b, checked as u32);
        }
    }
    put_u32(
        &mut b,
        match u.pointer {
            None => 0,
            Some(Pointer::Arrow) => 1,
            Some(Pointer::Text) => 2,
            Some(Pointer::Hand) => 3,
        },
    );
    match u.gap_y {
        None => put_u32(&mut b, 0),
        Some(y) => {
            put_u32(&mut b, 1);
            put_u32(&mut b, y.to_bits());
        }
    }
    // 0: no answer; 1: no block there; 2: a block, its first line, the next block's line
    // (0 for none), then 1 and the two fractions, or 0.
    match u.block {
        None => put_u32(&mut b, 0),
        Some(None) => put_u32(&mut b, 1),
        Some(Some(l)) => {
            put_u32(&mut b, 2);
            put_u32(&mut b, l.first);
            put_u32(&mut b, l.next.unwrap_or(0));
            match l.at {
                None => put_u32(&mut b, 0),
                Some((y, x)) => {
                    put_u32(&mut b, 1);
                    put_u32(&mut b, y.to_bits());
                    put_u32(&mut b, x.to_bits());
                }
            }
        }
    }
    // Written only when there is one, so every other update keeps its bytes; a reader too old
    // to know it reads past the end. A picture the message cannot carry is left out.
    let size = prefix
        .len()
        .checked_add(u.pixels.len())
        .and_then(|size| size.checked_add(b.len()))
        .and_then(|size| size.checked_add(copied.map_or(0, |(_, bytes)| bytes)))
        .ok_or(io::ErrorKind::InvalidInput)?;
    let picture = u.picture.as_ref().filter(|p| p.is_whole()).and_then(|p| {
        let total = size.checked_add(20)?.checked_add(p.rgba.len())?;
        (total <= limit).then_some((p, total))
    });
    write_header(w, UPDATE, picture.map_or(size, |(_, total)| total))?;
    w.write_all(prefix)?;
    w.write_all(&u.pixels)?;
    // A clipboard reply can take almost an entire packet. Write the borrowed strings
    // directly, the same way as the frame and picture pixels.
    if let Some(((text, html), _)) = copied {
        w.write_all(&b[..clipboard_start])?;
        for value in [text, html] {
            w.write_all(&(value.len() as u32).to_le_bytes())?;
            w.write_all(value.as_bytes())?;
        }
        w.write_all(&b[clipboard_start..])?;
    } else {
        w.write_all(&b)?;
    }
    if let Some((p, _)) = picture {
        let header = [1, p.width, p.height, p.capped as u32, p.rgba.len() as u32];
        w.write_all(header.map(u32::to_le_bytes).as_flattened())?;
        w.write_all(&p.rgba)?;
    }
    w.flush()
}

/// Reads one update; `None` at the end of the stream (the server ended).
pub fn read_update(r: &mut impl Read) -> io::Result<Option<Update>> {
    loop {
        let Some((kind, body)) = read_message(r)? else {
            return Ok(None);
        };
        if kind != UPDATE {
            continue;
        }
        let mut f = Fields(&body);
        let width = f.u32()?;
        let height = f.u32()?;
        let top = f.f32()?;
        let total = f.f32()?;
        let shift = f.u32()? as i32;
        let has = f.u32()?;
        let (first, count) = (f.u32()?, f.u32()?);
        let micros = f.u32()?;
        let answers = f.u32()?;
        let line = f.f32()?;
        let band = (has != 0).then_some((first, count));
        let pixels = f.bytes()?;
        frame_bytes(width, height, shift, band, pixels.len())
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid preview frame"))?;
        let pixels = copy_received(pixels, ReceiveBuffer::Frame)?;
        let selection = if f.u32()? != 0 {
            let n = f.count(16)?;
            let mut rects = Vec::new();
            reserve(&mut rects, n, ReceiveBuffer::Selection)?;
            for _ in 0..n {
                rects.push([f.f32()?, f.f32()?, f.f32()?, f.f32()?]);
            }
            Some(rects)
        } else {
            None
        };
        let copied = if f.u32()? != 0 {
            Some(Copied {
                text: f.string()?,
                html: f.string()?,
            })
        } else {
            None
        };
        let task = if f.u32()? != 0 {
            Some((f.u32()?, f.u32()? != 0))
        } else {
            None
        };
        let pointer = match f.u32()? {
            1 => Some(Pointer::Arrow),
            2 => Some(Pointer::Text),
            3 => Some(Pointer::Hand),
            _ => None,
        };
        let gap_y = if f.u32()? != 0 { Some(f.f32()?) } else { None };
        let block = match f.u32()? {
            0 => None,
            1 => Some(None),
            _ => {
                let first = f.u32()?;
                let next = f.u32()?;
                let at = if f.u32()? != 0 {
                    Some((f.f32()?, f.f32()?))
                } else {
                    None
                };
                Some(Some(BlockLines {
                    first,
                    next: (next != 0).then_some(next),
                    at,
                }))
            }
        };
        // An update from a server that writes no picture ends here.
        let picture = if !f.0.is_empty() && f.u32()? != 0 {
            let (width, height, capped) = (f.u32()?, f.u32()?, f.u32()? != 0);
            let rgba = f.bytes()?;
            if !Picture::has_whole_pixels(width, height, rgba.len()) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "invalid preview picture",
                ));
            }
            let rgba = copy_received(rgba, ReceiveBuffer::Picture)?;
            Some(Picture {
                width,
                height,
                rgba,
                capped,
            })
        } else {
            None
        };
        return Ok(Some(Update {
            width,
            height,
            top,
            total,
            shift,
            band,
            pixels,
            micros,
            answers,
            line,
            selection,
            copied,
            task,
            pointer,
            gap_y,
            block,
            picture,
        }));
    }
}

#[cfg(test)]
#[path = "wire_budget_tests.rs"]
mod budget_tests;

/// Reads the server's first line; false when it is not [`MAGIC`].
pub fn read_magic(r: &mut impl Read) -> bool {
    let mut got = [0u8; 12];
    r.read_exact(&mut got).is_ok() && &got == MAGIC
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointer_documentation_links_to_the_picture_opening_opt_in() {
        let wire = include_str!("wire.rs");
        let (before_pointer, _) = wire.split_once("pub enum Pointer {").unwrap();
        let (_, doc) = before_pointer.rsplit_once("/// The cursor ").unwrap();
        assert!(doc.contains("[`Request::Pictures`]") && doc.contains("`open`"));
    }

    /// Audit 4, E10: a count is held to the bytes the message has left.
    #[test]
    fn a_count_larger_than_what_follows_is_refused_before_anything_is_set_aside() {
        let mut body = Vec::new();
        put_u32(&mut body, 3);
        body.extend_from_slice(&[0; 32]);
        assert!(
            Fields(&body).count(16).is_err(),
            "3 records of 16 in 32 bytes"
        );
        let mut body = Vec::new();
        put_u32(&mut body, 2);
        body.extend_from_slice(&[0; 32]);
        assert_eq!(Fields(&body).count(16).unwrap(), 2);
        let mut body = Vec::new();
        put_u32(&mut body, u32::MAX);
        assert!(Fields(&body).count(16).is_err());
    }

    #[test]
    fn requests_and_updates_go_over_a_pipe_unchanged() {
        let reqs = [
            Request::Text {
                text: "# Başlık\n".into(),
                base_dir: Some(PathBuf::from("/notes")),
            },
            Request::Text {
                text: String::new(),
                base_dir: None,
            },
            Request::View {
                width: 640,
                height: 480,
                scale: 1.5,
                dark: true,
            },
            Request::Follow {
                line: 12,
                column: 3,
            },
            Request::Scroll { by: -48.0 },
            Request::Align {
                line: 41.25,
                tail: 300.0,
                end: 340.5,
            },
            Request::Press {
                x: 12.5,
                y: 300.0,
                clicks: 2,
            },
            Request::Drag { x: 40.0, y: -3.0 },
            Request::Release,
            Request::SelectAll,
            Request::Unselect,
            Request::Copy,
            Request::Hover { x: 3.5, y: 70.0 },
            Request::Gap {
                gap: Some((5, 9, 120.5)),
            },
            Request::Gap { gap: None },
            Request::BlockAt { x: 3.0, y: 44.5 },
            Request::BlockOfLine { line: 12 },
            Request::Unfollow,
            Request::Pictures {
                cap: true,
                open: false,
            },
            Request::Pictures {
                cap: false,
                open: true,
            },
            Request::Quit,
        ];
        let mut buf = Vec::new();
        for r in &reqs {
            write_request(&mut buf, r).unwrap();
        }
        let mut rd = &buf[..];
        for r in &reqs {
            assert_eq!(read_request(&mut rd).unwrap().as_ref(), Some(r));
        }
        assert_eq!(read_request(&mut rd).unwrap(), None);

        let u = Update {
            width: 2,
            height: 3,
            top: 10.0,
            total: 900.0,
            shift: -1,
            band: Some((2, 1)),
            pixels: vec![7; 8],
            micros: 1234,
            answers: 3,
            line: 17.5,
            selection: Some(vec![[1.0, 2.0, 3.0, 4.0], [5.0, 6.0, 7.0, 8.5]]),
            copied: Some(Copied {
                text: "Başlık".into(),
                html: "<b>Başlık</b>".into(),
            }),
            task: Some((40, true)),
            pointer: Some(Pointer::Hand),
            gap_y: Some(310.0),
            block: Some(Some(BlockLines {
                first: 5,
                next: None,
                at: Some((0.25, 0.5)),
            })),
            picture: Some(Picture {
                width: 2,
                height: 1,
                rgba: vec![1, 2, 3, 4, 5, 6, 7, 8],
                capped: true,
            }),
        };
        let mut buf = Vec::new();
        write_update(&mut buf, &u).unwrap();
        assert_eq!(read_update(&mut &buf[..]).unwrap(), Some(u));
        // No block at the point is not the same as no answer; a next block's line comes back.
        let lines = BlockLines {
            first: 3,
            next: Some(8),
            at: None,
        };
        for block in [Some(None), Some(Some(lines)), None] {
            let u = Update {
                block,
                ..Update::ack(1)
            };
            let mut buf = Vec::new();
            write_update(&mut buf, &u).unwrap();
            assert_eq!(read_update(&mut &buf[..]).unwrap(), Some(u));
        }
        // Nothing selected is not the same as the selection unchanged.
        for selection in [Some(vec![]), None] {
            let u = Update {
                selection,
                ..Update::ack(1)
            };
            let mut buf = Vec::new();
            write_update(&mut buf, &u).unwrap();
            assert_eq!(read_update(&mut &buf[..]).unwrap(), Some(u));
        }
    }

    /// A picture goes over the pipe only when there is one: an update with none keeps the bytes
    /// it had before pictures were answered, and one from such a server reads as none.
    #[test]
    fn a_message_body_is_reserved_before_it_is_read() {
        let mut data = &write_test_update()[..];
        let original = data.len();
        let error =
            without_reservation(ReceiveBuffer::Message, || read_update(&mut data)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::OutOfMemory);
        assert_eq!(data.len(), original - 8);
    }

    #[test]
    fn a_received_frame_copy_can_fail_to_reserve() {
        let error = without_reservation(ReceiveBuffer::Frame, || {
            read_update(&mut &write_test_update()[..])
        })
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::OutOfMemory);
    }

    #[test]
    fn a_received_picture_copy_can_fail_to_reserve() {
        let error = without_reservation(ReceiveBuffer::Picture, || {
            read_update(&mut &write_test_update()[..])
        })
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::OutOfMemory);
    }

    #[test]
    fn malformed_picture_dimensions_are_rejected_before_its_copy() {
        let mut packet = write_test_update();
        let width = packet.len() - 20;
        packet[width..width + 4].copy_from_slice(&2u32.to_le_bytes());
        let error = without_reservation(ReceiveBuffer::Picture, || {
            read_update(&mut packet.as_slice())
        })
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn a_failed_borrowed_display_reservation_blanks_the_old_pixels_in_place() {
        let update = read_update(&mut &write_test_update()[..]).unwrap().unwrap();
        let mut pixels = vec![71; 4];
        let mut size = (1, 1);
        let result = without_reservation(ReceiveBuffer::Display, || {
            update.apply(&mut pixels, &mut size)
        });
        assert!(!result);
        assert_eq!(size, (1, 1));
        assert_eq!(pixels, [0; 4]);
    }

    fn write_test_update() -> Vec<u8> {
        let update = Update {
            width: 64,
            height: 1,
            pixels: vec![61; 256],
            picture: Some(Picture {
                width: 1,
                height: 1,
                rgba: vec![50; 4],
                capped: false,
            }),
            ..Update::default()
        };
        let mut packet = Vec::new();
        write_update(&mut packet, &update).unwrap();
        packet
    }

    #[test]
    fn preview_packets_stream_the_original_frame_and_picture_buffers() {
        struct PixelWrites<'a> {
            frame: &'a [u8],
            picture: &'a [u8],
            seen: (bool, bool),
        }

        impl Write for PixelWrites<'_> {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                self.seen.0 |= std::ptr::eq(bytes, self.frame);
                self.seen.1 |= std::ptr::eq(bytes, self.picture);
                Ok(bytes.len())
            }

            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        let update = Update {
            width: 1,
            height: 2,
            pixels: vec![70; 8],
            picture: Some(Picture {
                width: 1,
                height: 1,
                rgba: vec![50; 4],
                capped: false,
            }),
            ..Update::ack(1)
        };
        let mut writer = PixelWrites {
            frame: &update.pixels,
            picture: &update.picture.as_ref().unwrap().rgba,
            seen: (false, false),
        };
        write_update(&mut writer, &update).unwrap();
        assert_eq!(writer.seen, (true, true));
    }

    #[test]
    fn a_picture_is_written_only_when_there_is_one_and_a_broken_one_is_refused() {
        let plain = Update {
            task: Some((4, false)),
            ..Update::ack(2)
        };
        let mut without = Vec::new();
        write_update(&mut without, &plain).unwrap();
        assert_eq!(read_update(&mut &without[..]).unwrap(), Some(plain.clone()));
        let with = Update {
            picture: Some(Picture {
                width: 1,
                height: 1,
                rgba: vec![9, 8, 7, 255],
                capped: false,
            }),
            ..plain.clone()
        };
        let mut bytes = Vec::new();
        write_update(&mut bytes, &with).unwrap();
        assert_eq!(bytes.len(), without.len() + 4 * 5 + 4);
        assert_eq!(read_update(&mut &bytes[..]).unwrap(), Some(with.clone()));
        // A picture whose pixels are not its size is not written, and not read.
        let short = Update {
            picture: Some(Picture {
                rgba: vec![1, 2, 3],
                ..with.picture.clone().unwrap()
            }),
            ..plain.clone()
        };
        let mut bytes = Vec::new();
        write_update(&mut bytes, &short).unwrap();
        assert_eq!(bytes, without);
        let mut forged = without.clone();
        let body = [1u32, 2, 2, 0, 3]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .chain([1, 2, 3])
            .collect::<Vec<u8>>();
        forged.extend_from_slice(&body);
        let len = (forged.len() - 8) as u32;
        forged[4..8].copy_from_slice(&len.to_le_bytes());
        assert!(read_update(&mut &forged[..]).is_err());
    }

    #[test]
    fn a_band_moves_the_kept_rows_and_fills_the_new_ones() {
        // Three rows of one pixel: rows 0, 1, 2 hold 0, 1, 2.
        let mut frame: Vec<u8> = [0u8, 1, 2].iter().flat_map(|&v| [v; 4]).collect();
        let mut size = (1, 3);
        // Scrolled down one row: the kept rows move up, the last row is new.
        let u = Update {
            width: 1,
            height: 3,
            shift: 1,
            band: Some((2, 1)),
            pixels: vec![9; 4],
            ..Update::default()
        };
        assert!(u.apply(&mut frame, &mut size));
        assert_eq!(frame.chunks(4).map(|p| p[0]).collect::<Vec<_>>(), [1, 2, 9]);
        // A band for a copy of another size is refused.
        let mut other = (2, 3);
        assert!(!u.apply(&mut frame, &mut other));
    }

    #[test]
    fn an_invalid_update_blanks_the_display_instead_of_shifting_stale_pixels() {
        let mut size = (1, 3);
        for (width, height, shift, band) in [
            (1, 3, 1, Some((3, 1))),
            (1, 3, 4, Some((2, 1))),
            (u32::MAX, u32::MAX, 0, None),
        ] {
            let mut frame: Vec<u8> = (1..=12).collect();
            let update = Update {
                width,
                height,
                shift,
                band,
                pixels: vec![0; 4],
                ..Update::default()
            };
            assert!(!update.apply(&mut frame, &mut size));
            assert_eq!(frame, [0; 12]);
            assert_eq!(size, (1, 3));
            assert!(!update.clone().apply_owned(&mut frame, &mut size));
            assert!(frame.is_empty());
            assert_eq!(size, (0, 0));
            size = (1, 3);
            let mut wire = Vec::new();
            write_update(&mut wire, &update).unwrap();
            assert!(read_update(&mut wire.as_slice()).is_err());
        }
    }
}

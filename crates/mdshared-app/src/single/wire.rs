//! Authenticate both ends before sending the existing application message. The client's
//! first flight is only a fresh nonce. Proofs bind both nonces and the speaker's role,
//! so a listener cannot echo a sender's proof or reuse one from an earlier connection.

use super::record::random;
use crate::sister::{MAX_TEXT, Request, doc_id, raw};
use crate::update::Sha256;
use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};

type Block = [u8; 32];

fn proof(key: &Block, role: u8, client: &Block, server: &Block) -> Block {
    // HMAC-SHA256 with the 32-byte key padded to SHA-256's 64-byte block size.
    let hash = |pad, parts: &[&[u8]]| {
        let mut block = [pad; 64];
        for (byte, key) in block.iter_mut().zip(key) {
            *byte ^= key;
        }
        let mut hash = Sha256::new();
        hash.update(&block);
        for part in parts {
            hash.update(part);
        }
        hash.finish()
    };
    hash(0x5c, &[&hash(0x36, &[&[role], client, server])])
}

fn matches(actual: &Block, expected: Block) -> bool {
    // Keep each step opaque to the optimizer so it cannot replace this with an
    // early-exit byte comparison. Always compare all 32 bytes.
    actual
        .iter()
        .zip(expected)
        .fold(0, |acc, (a, b)| std::hint::black_box(acc | (a ^ b)))
        == 0
}

fn block(r: &mut impl Read) -> Option<Block> {
    let mut bytes = [0; 32];
    r.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

pub(super) fn challenge(r: &mut impl BufRead, w: &mut impl Write, key: &Block) -> Option<Block> {
    let client = random()?;
    w.write_all(&client).ok()?;
    let server = block(r)?;
    if !matches(&block(r)?, proof(key, b'S', &client, &server)) {
        return None;
    }
    Some(proof(key, b'C', &client, &server))
}

pub(super) fn reply(r: &mut impl BufRead) -> Option<String> {
    line(r, 32).map(|s| s.trim().to_owned())
}

#[cfg(test)]
fn exchange(
    r: &mut impl BufRead,
    w: &mut impl Write,
    key: &Block,
    message: &[u8],
) -> Option<String> {
    let proof = challenge(r, w, key)?;
    w.write_all(&proof).ok()?;
    w.write_all(message).ok()?;
    reply(r)
}

pub(super) fn authenticate(r: &mut impl Read, w: &mut impl Write, key: &Block) -> Option<()> {
    let client = block(r)?;
    let server = random()?;
    w.write_all(&[server, proof(key, b'S', &client, &server)].concat())
        .ok()?;
    matches(&block(r)?, proof(key, b'C', &client, &server)).then_some(())
}

const MAX_LINE: usize = 64 * 1024;
const MAX_HEADER: usize = 1024 * 1024;
const MAX_SELECTION: usize = 8 * 1024 * 1024;
const MAX_FIELDS: usize = 256;
// An older authenticated reader rejects this first line before it can queue any paths.
const SELECTION: &str = "\0mdshared paths 1";

/// The line that carries `path`, its LF included, and whether it is a `?raw=` line; `None` for a
/// path the wire cannot represent (one with no absolute form, one with a NUL, which no file can
/// have, or one whose line passes the line limit). A path that is valid Unicode without a line
/// feed goes as itself, as it always has, ending in CRLF when it ends in CR so that byte is not
/// taken for the terminator; any other goes as `?raw=<escaped bytes>` (`sister::raw`).
pub(super) fn path_line(path: &Path) -> Option<(String, bool)> {
    let absolute = std::path::absolute(path).ok()?;
    if !absolute.is_absolute() || absolute.as_os_str().as_encoded_bytes().contains(&0) {
        return None;
    }
    let (mut line, raw) = match raw::plain(&absolute) {
        Some(plain) => (plain.to_owned(), false),
        None => (format!("?{}={}", raw::KEY, raw::escape(&absolute)), true),
    };
    line.push_str(if line.ends_with('\r') { "\r\n" } else { "\n" });
    (line.len() <= MAX_LINE).then_some((line, raw))
}

/// The message that asks a receiver whether it reads `?raw=` lines without asking it anything
/// else: a `?raw` line with no path. A receiver that reads them answers `ok raw` and queues
/// nothing; one that predates them skips the line as an unknown option and answers `ok` to
/// what is then an empty launch, a no-op either way.
pub(super) fn raw_probe(app: &str) -> Vec<u8> {
    format!("{app}\n?{}\n\n", raw::KEY).into_bytes()
}

/// Whether a message's lines hold a `?raw` line, with or without a path: the receiver then
/// answers with ` raw` after its `ok`, so the sender knows the paths in them were read.
pub(super) fn has_raw(fields: &[String]) -> bool {
    fields.iter().any(|field| {
        field
            .strip_prefix('?')
            .and_then(|option| option.strip_prefix(raw::KEY))
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('='))
    })
}

/// Small selections keep the ordinary header. A large one begins with a selection
/// marker, then sends ordinary path batches and an empty line to commit the selection.
/// Skip paths the wire cannot represent ([`path_line`]). Refuse a nonempty selection if none
/// can be sent. Check the total before sending any batch and return the sent count.
pub(super) fn write_paths(
    app: &str,
    paths: &[PathBuf],
    writer: &mut impl Write,
) -> io::Result<usize> {
    if app.len() >= MAX_LINE || app.ends_with('\r') || app.contains('\n') || app == SELECTION {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let prefix = format!("{app}\n");
    let mut message = prefix.as_bytes().to_vec();
    let mut batch_start = 0;
    let mut fields = 0;
    let mut count = 0;
    for path in paths {
        let Some((line, _)) = path_line(path) else {
            continue;
        };
        let len = line.len();
        if fields == MAX_FIELDS || message.len() - batch_start + len + 1 > MAX_HEADER {
            message.push(b'\n');
            batch_start = message.len();
            message.extend_from_slice(prefix.as_bytes());
            fields = 0;
        }
        let framing = if batch_start == 0 {
            1
        } else {
            SELECTION.len() + 3
        };
        if message.len() + len + framing > MAX_SELECTION {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        message.extend_from_slice(line.as_bytes());
        fields += 1;
        count += 1;
    }
    if count == 0 && !paths.is_empty() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    message.push(b'\n');
    if batch_start != 0 {
        writeln!(writer, "{SELECTION}")?;
    }
    writer.write_all(&message)?;
    if batch_start != 0 {
        writer.write_all(b"\n")?;
    }
    Ok(count)
}

/// A complete UTF-8 line; the limit includes the LF. EOF or a limit is never a terminator.
fn line(r: &mut impl BufRead, limit: usize) -> Option<String> {
    let mut bytes = Vec::new();
    r.take(limit as u64).read_until(b'\n', &mut bytes).ok()?;
    (bytes.pop()? == b'\n').then_some(())?;
    if bytes.last() == Some(&b'\r') {
        bytes.pop();
    }
    String::from_utf8(bytes).ok()
}

pub(super) enum Header {
    Message(Vec<String>),
    /// The paths of a large selection, and whether any came on a `?raw=` line.
    Selection(Vec<Request>, bool),
}

pub(super) fn read_header(r: &mut impl BufRead, app: &str) -> Option<Header> {
    let mut selection = r.take(MAX_SELECTION as u64);
    let first = line(&mut selection, MAX_LINE)?;
    if first == SELECTION {
        // Stage only path bytes until commit. A fresh cap for each batch sits
        // inside the complete selection's byte limit and the same read deadline.
        let mut paths = Vec::new();
        let mut batches = 0;
        let mut any_raw = false;
        loop {
            let mut batch = (&mut selection).take(MAX_HEADER as u64);
            let next = line(&mut batch, MAX_LINE)?;
            if next.is_empty() {
                return (batches >= 2).then(|| {
                    Header::Selection(paths.into_iter().map(Request::new).collect(), any_raw)
                });
            }
            if next != app {
                return None;
            }
            let batch = fields(&mut batch)?;
            if batch.is_empty() {
                return None;
            }
            for field in batch {
                let escaped = field
                    .strip_prefix('?')
                    .and_then(|option| option.strip_prefix(raw::KEY))
                    .and_then(|rest| rest.strip_prefix('='));
                let path = match escaped {
                    Some(value) => raw::unescape(value)?,
                    None => PathBuf::from(&field),
                };
                if !path.is_absolute() {
                    return None;
                }
                any_raw |= escaped.is_some();
                paths.push(path);
            }
            batches += 1;
        }
    }
    let first_bytes = MAX_SELECTION as u64 - selection.limit();
    let mut header = selection.take(MAX_HEADER as u64 - first_bytes);
    (first == app).then(|| fields(&mut header).map(Header::Message))?
}

#[cfg(test)]
pub(super) fn header(r: &mut impl BufRead, app: &str) -> Option<Vec<String>> {
    match read_header(r, app)? {
        Header::Message(fields) => Some(fields),
        Header::Selection(..) => None,
    }
}

fn fields(r: &mut impl BufRead) -> Option<Vec<String>> {
    let mut body = Vec::new();
    loop {
        let field = line(r, MAX_LINE)?;
        if field.is_empty() {
            return Some(body);
        }
        if body.len() == MAX_FIELDS {
            return None;
        }
        body.push(field);
    }
}

/// The announced text length, or `Some(None)` if none was announced. Refuse malformed,
/// over-cap or conflicting declarations before any request goes to a receiver.
pub(super) fn checked_text_length(body: &[String]) -> Option<Option<usize>> {
    let mut length = None;
    for field in body {
        if field == "?text" {
            return None;
        }
        if let Some(value) = field.strip_prefix("?text=") {
            if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let count = value.parse().ok()?;
            if count > MAX_TEXT || length.is_some_and(|first| first != count) {
                return None;
            }
            length = Some(count);
        }
    }
    Some(length)
}

/// Count the requests the header would produce, without cloning its shared strings. A
/// header must also fit the header byte cap after its strings are copied into each request.
/// As in `Request::parse`, the last value for a shared field wins, and only a document
/// keeps a title or supplies a destination when there are no path lines.
pub(super) fn bounded_destinations(body: &[String]) -> Option<usize> {
    let (mut paths, mut path_bytes, mut doc, mut title, mut from) = (0, 0, 0, 0, 0);
    for field in body {
        let path = if let Some(option) = field.strip_prefix('?') {
            let (key, value) = option.split_once('=').unwrap_or((option, ""));
            match key {
                "path" | raw::KEY => Some(value),
                "doc" => {
                    doc = doc_id(value).map_or(0, str::len);
                    None
                }
                "title" => {
                    title = value.len();
                    None
                }
                "from" => {
                    from = value.len();
                    None
                }
                _ => None,
            }
        } else {
            Some(field.as_str())
        };
        if let Some(path) = path {
            paths += 1;
            path_bytes += path.len();
        }
    }
    let destinations = paths.max(usize::from(doc != 0));
    let shared = from + doc + if doc == 0 { 0 } else { title };
    (path_bytes + destinations.saturating_mul(shared) <= MAX_HEADER).then_some(destinations)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::single::record::Record;
    use std::io::{BufReader, Cursor};

    #[test]
    fn a_selection_requires_a_commit_after_the_last_batch() {
        let paths: Vec<_> = (0..300).map(|i| PathBuf::from(i.to_string())).collect();
        let mut bytes = Vec::new();
        assert_eq!(write_paths("app", &paths, &mut bytes).unwrap(), paths.len());
        assert!(matches!(
            read_header(&mut Cursor::new(&bytes), "app"),
            Some(Header::Selection(requests, false)) if requests.len() == paths.len()
        ));
        assert_eq!(bytes.pop(), Some(b'\n'));
        assert!(read_header(&mut Cursor::new(&bytes), "app").is_none());
    }

    #[test]
    fn a_selection_enforces_the_batch_limit_and_the_overall_limit_separately() {
        let path = std::path::absolute("note.md").unwrap();
        let mut field = path.to_str().unwrap().to_owned();
        field.push_str(&"x".repeat(MAX_LINE - field.len() - 1));
        field.push('\n'); // Exactly 64 KiB on the wire.
        let batch = format!("app\n{}\n", field.repeat(15));
        let marker = format!("{SELECTION}\n");
        for count in [2, 8] {
            let input = format!("{marker}{}\n", batch.repeat(count));
            assert!(matches!(
                read_header(&mut input.as_bytes(), "app"),
                Some(Header::Selection(paths, false)) if paths.len() == 15 * count
            ));
        }
        let too_big = format!("{marker}{}\n", batch.repeat(9));
        assert!(read_header(&mut too_big.as_bytes(), "app").is_none());
        let too_wide = format!("{marker}{batch}app\n{}\n\n", field.repeat(16));
        assert!(read_header(&mut too_wide.as_bytes(), "app").is_none());
    }

    #[test]
    fn the_hmac_matches_a_known_answer_and_binds_both_nonces_and_the_role() {
        let key = std::array::from_fn(|i| i as u8);
        let client = std::array::from_fn(|i| i as u8 + 32);
        let server = std::array::from_fn(|i| i as u8 + 64);
        // Python hmac.digest(key, b'S' + client + server, 'sha256').
        let expected = [
            0x67, 0x60, 0xb2, 0x76, 0x1b, 0x9e, 0xa1, 0x2b, 0xd2, 0x9c, 0x6d, 0x4c, 0x40, 0x58,
            0xe3, 0x1c, 0x48, 0xa2, 0x2b, 0x76, 0xa6, 0xb5, 0x72, 0xe0, 0xa4, 0x03, 0x6e, 0xbf,
            0xa7, 0xe2, 0x4d, 0x79,
        ];
        assert!(matches(&expected, proof(&key, b'S', &client, &server)));
        assert!(!matches(&expected, proof(&key, b'C', &client, &server)));
        let mut changed_client = client;
        changed_client[0] ^= 1;
        assert!(!matches(
            &expected,
            proof(&key, b'S', &changed_client, &server)
        ));
        let mut changed_server = server;
        changed_server[31] ^= 1;
        assert!(!matches(
            &expected,
            proof(&key, b'S', &client, &changed_server)
        ));
        for i in 0..32 {
            let mut changed = expected;
            changed[i] ^= 1;
            assert!(!matches(&changed, expected));
        }
    }

    #[test]
    fn a_client_without_the_secret_is_refused() {
        // Valid frame sizes, but the peer knows no key. Authentication must stop before
        // the payload reader can inspect even the application's name.
        let mut input = Cursor::new([&[0x17; 64][..], b"app\n\n"].concat());
        assert!(authenticate(&mut input, &mut Vec::new(), &[0x31; 32]).is_none());
        assert_eq!(input.position(), 64);
    }

    #[test]
    fn the_owner_of_a_stale_port_receives_neither_paths_nor_text() {
        use crate::single::{directory, hold_lock, instance_record};
        let dir = std::env::temp_dir().join(format!("mdshared-reused-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let settings = dir.join("settings.ini");
        let private = directory(&settings, true).unwrap();
        let (lock, _) = hold_lock(&private, std::thread::sleep)
            .unwrap()
            .publish(&private, 12345)
            .unwrap();
        let cached = instance_record(&settings).unwrap();
        drop(lock);
        assert!(
            instance_record(&settings).is_none(),
            "the port file outlived its owner"
        );
        // The harder race: the sender read the record just before the owner exited.
        // The peer at the saved port now answers, but does not know that listener's key.
        let mut written = Vec::new();
        // A valid-sized but incorrect proof, followed by the normal success reply.
        let mut peer = Cursor::new([&[0; 64][..], b"ok\n"].concat());
        assert!(
            exchange(
                &mut peer,
                &mut written,
                &cached.key,
                b"app\n/file\n?text=7\n\nunsaved"
            )
            .is_none()
        );
        assert_eq!(written.len(), 32, "only the fresh nonce travels");
        drop(private);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn oversized_or_incomplete_headers_are_rejected_as_a_whole() {
        let long = "x".repeat(MAX_LINE);
        assert!(header(&mut format!("{long}\n\n").as_bytes(), &long).is_none());
        assert!(header(&mut format!("app\nok\n{long}\n\n").as_bytes(), "app").is_none());
        assert!(
            header(
                &mut format!("app\n{}\n", "a\n".repeat(MAX_FIELDS + 1)).as_bytes(),
                "app"
            )
            .is_none()
        );
        let wide = ("x".repeat(MAX_LINE - 1) + "\n").repeat(MAX_HEADER / MAX_LINE);
        assert!(header(&mut format!("app\n{wide}\n").as_bytes(), "app").is_none());
        assert!(header(&mut b"app\nok\n".as_slice(), "app").is_none());
        assert!(header(&mut format!("app\n{}\n\n", &long[1..]).as_bytes(), "app").is_some());
    }

    #[test]
    fn two_copies_using_the_private_record_exchange_a_document() {
        let dir = std::env::temp_dir().join(format!("mdshared-auth-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let settings = dir.join("settings.ini");
        let private = super::super::directory(&settings, true).unwrap();
        let path = super::super::authenticated_port_file(&settings);
        std::fs::write(&path, b"12345").unwrap();
        assert!(
            Record::load(&private).is_none(),
            "never trust a legacy port"
        );
        let listener = Record::publish(&private, 12345).unwrap();
        let sender = Record::load(&private).unwrap();
        assert_eq!(sender.port, listener.port);
        let (sr, mut cw) = std::io::pipe().unwrap();
        let (cr, mut sw) = std::io::pipe().unwrap();
        let receiver = std::thread::spawn(move || {
            let mut sr = BufReader::new(sr);
            authenticate(&mut sr, &mut sw, &listener.key).unwrap();
            assert_eq!(header(&mut sr, "app").unwrap(), ["?doc=d", "?text=4"]);
            let mut text = [0; 4];
            sr.read_exact(&mut text).unwrap();
            assert_eq!(&text, b"note");
            sw.write_all(b"ok doc\n").unwrap();
        });
        assert_eq!(
            exchange(
                &mut BufReader::new(cr),
                &mut cw,
                &sender.key,
                b"app\n?doc=d\n?text=4\n\nnote"
            )
            .as_deref(),
            Some("ok doc")
        );
        receiver.join().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut mode = std::fs::metadata(&path).unwrap().permissions();
            assert_eq!(mode.mode() & 0o077, 0);
            mode.set_mode(0o644);
            std::fs::set_permissions(&path, mode).unwrap();
            assert!(Record::load(&private).is_none());
        }
        drop(private);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

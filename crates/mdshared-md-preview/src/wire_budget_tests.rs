//! Boundaries shared by the preview writer and reader.

use super::*;

#[derive(Default)]
struct FramePacket {
    len: usize,
    framing: Vec<u8>,
}

impl Write for FramePacket {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.len += bytes.len();
        // Save the headers and metadata, without keeping another pixel buffer.
        if bytes.len() < 1024 {
            self.framing.extend_from_slice(bytes);
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn encoded_frame(update: &Update, expected_body: usize) -> FramePacket {
    let mut packet = FramePacket::default();
    write_update_with_limit(&mut packet, update, MAX_MESSAGE).unwrap();
    let header = &packet.framing[..8];
    assert_eq!(u32_at_header(header), expected_body);
    assert_eq!(packet.len, expected_body + header.len());
    // Test the real reader's header check without reserving a second huge buffer.
    let err =
        without_reservation(ReceiveBuffer::Message, || read_update(&mut &header[..])).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::OutOfMemory);
    packet
}

fn u32_at_header(header: &[u8]) -> usize {
    u32::from_le_bytes(header[4..8].try_into().unwrap()) as usize
}

#[test]
fn an_eight_k_frame_fits_with_and_without_fixed_answers() {
    let mut update = Update {
        width: 8192,
        height: 8192,
        pixels: vec![0; 8192 * 8192 * 4],
        ..Update::default()
    };
    encoded_frame(&update, 268_435_456 + 48 + 24);

    update.selection = Some(Vec::new());
    update.copied = Some(Copied::default());
    update.task = Some((1, true));
    update.gap_y = Some(13.0);
    update.block = Some(Some(BlockLines {
        first: 2,
        next: Some(4),
        at: Some((0.5, 0.5)),
    }));
    encoded_frame(&update, MAX_MESSAGE);

    update.task = None;
    update.gap_y = None;
    update.block = None;
    update.selection = Some(vec![[1.0; 4]; 3]);
    update.copied = Some(Copied {
        text: "The clipboard text arrives after the largest frame.".into(),
        html: String::new(),
    });
    let mut packet = FramePacket::default();
    write_update_with_limit(&mut packet, &update, MAX_MESSAGE).unwrap();
    let first_framing = 8 + FRAME_PREFIX_BYTES + EMPTY_TRAILER_BYTES;
    assert_eq!(
        u32_at_header(&packet.framing),
        MAX_FRAME_BYTES + first_framing - 8
    );
    let mut rest = &packet.framing[first_framing..];
    let follow_up = read_update(&mut rest).unwrap().unwrap();
    assert!(follow_up.is_ack());
    assert_eq!(follow_up.answers, 0);
    assert_eq!(follow_up.selection, update.selection);
    assert_eq!(follow_up.copied, update.copied);
    assert!(rest.is_empty());
}

#[test]
fn a_picture_at_the_v7_limit_requires_the_readers_capability() {
    let request = Request::Scroll { by: 1.0 };
    let mut input = Vec::new();
    advertise_full_frames(&mut input).unwrap();
    write_request(&mut input, &request).unwrap();
    // A server using the earlier reader skips the unknown kind and gets the
    // first ordinary request without an extra answer.
    assert_eq!(
        read_request(&mut input.as_slice()).unwrap(),
        Some(request.clone())
    );
    let mut advertised = false;
    assert_eq!(
        read_request_with_capability(&mut input.as_slice(), || advertised = true).unwrap(),
        Some(request)
    );
    assert!(advertised);

    let update = Update {
        width: 8192,
        height: 5400,
        pixels: vec![0; 8192 * 5400 * 4],
        picture: Some(Picture {
            width: 8192,
            height: 2792,
            rgba: vec![0; 8192 * 2792 * 4],
            capped: true,
        }),
        ..Update::default()
    };
    let mut legacy = FramePacket::default();
    write_update(&mut legacy, &update).unwrap();
    assert_eq!(legacy.len, 8 + 176_947_200 + 72);
    assert_eq!(u32_at_header(&legacy.framing), legacy.len - 8);
    assert!(legacy.len - 8 <= LEGACY_MAX_MESSAGE);

    let limit = if advertised {
        MAX_MESSAGE
    } else {
        LEGACY_MAX_MESSAGE
    };
    let mut extended = FramePacket::default();
    write_update_with_limit(&mut extended, &update, limit).unwrap();
    assert_eq!(extended.len, 8 + 268_435_548);
    assert_eq!(u32_at_header(&extended.framing), extended.len - 8);
}

#[test]
fn an_empty_frame_does_not_supply_a_source_scroll_position() {
    assert_eq!(Update::default().page_line(), None);
    assert_eq!(Update::ack(1).page_line(), None);
    let frame = Update {
        width: 1,
        height: 1,
        line: 2.0,
        pixels: vec![0; 4],
        ..Update::default()
    };
    assert_eq!(frame.page_line(), Some(2.0));
}

#[test]
fn an_over_budget_header_is_rejected_before_writing_or_reserving() {
    let mut bytes = Vec::new();
    let length = MAX_MESSAGE + 1;
    assert_eq!(
        write_header(&mut bytes, UPDATE, length).unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );
    assert!(bytes.is_empty());

    let header = [UPDATE, length as u32].map(u32::to_le_bytes);
    let err = without_reservation(ReceiveBuffer::Message, || {
        read_update(&mut header.as_flattened())
    })
    .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
}

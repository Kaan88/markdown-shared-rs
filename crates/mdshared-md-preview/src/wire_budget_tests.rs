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
        if bytes.len() != MAX_FRAME_BYTES {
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
    write_update(&mut packet, update).unwrap();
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

    update.selection = Some(vec![[1.0; 4]]);
    update.copied = Some(Copied {
        text: "too much for this frame".into(),
        html: String::new(),
    });
    update.picture = Some(Picture {
        width: 1,
        height: 1,
        rgba: vec![1; 4],
        capped: false,
    });
    let packet = encoded_frame(&update, MAX_MESSAGE - 8);
    let mut fields = Fields(&packet.framing[8 + FRAME_PREFIX_BYTES..]);
    assert_eq!(fields.u32().unwrap(), 1, "clear the overlay");
    assert_eq!(fields.u32().unwrap(), 0, "no rectangles followed");
    assert_eq!(fields.u32().unwrap(), 0, "the clipboard reply did not fit");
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

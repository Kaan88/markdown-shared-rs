//! The editor's display-buffer retry through the preview server and wire.

use super::*;

#[test]
fn the_legacy_pipe_leaves_room_for_frame_metadata_until_the_reader_opts_in() {
    let mut server = Server::new();
    let request = Request::View {
        width: 8192,
        height: 8192,
        scale: 1.0,
        dark: false,
    };
    server.apply_with_frame_limit(request.clone(), wire::LEGACY_FRAME_BYTES);
    assert_eq!(server.size, Some((8192, 8191)));
    server.apply_with_frame_limit(request, wire::MAX_FRAME_BYTES);
    assert_eq!(server.size, Some((8192, 8192)));
}

#[test]
fn a_frame_and_its_deferred_selection_and_copy_answer_the_batch_once() {
    let mut server = Server::new();
    server.apply(Request::View {
        width: 320,
        height: 180,
        scale: 1.0,
        dark: false,
    });
    server.apply(Request::Text {
        text: text(3),
        base_dir: None,
    });
    server.apply(Request::SelectAll);
    server.apply(Request::Copy);
    let mut frame = server.frame().unwrap();
    (frame.selection, frame.copied) = server.selection_answer(true);
    frame.answers = 4;
    assert!(
        frame
            .selection
            .as_ref()
            .is_some_and(|rects| rects.len() >= 3)
    );
    assert!(
        frame
            .copied
            .as_ref()
            .is_some_and(|copied| !copied.text.is_empty())
    );

    let limit = frame.pixels.len() + 48 + 24 + 4 + 2 * 16;
    let mut packet = Vec::new();
    wire::write_update_with_limit(&mut packet, &frame, limit).unwrap();
    let mut input = packet.as_slice();
    let first = wire::read_update(&mut input).unwrap().unwrap();
    assert_eq!(first.answers, 4);
    assert_eq!(first.pixels, frame.pixels);
    assert_eq!((first.selection, first.copied), (None, None));
    let after = wire::read_update(&mut input).unwrap().unwrap();
    assert!(after.is_ack());
    assert_eq!(after.answers, 0);
    assert_eq!(
        (after.selection, after.copied),
        (frame.selection, frame.copied)
    );
    assert!(wire::read_update(&mut input).unwrap().is_none());
    assert_eq!(server.selection_answer(true), (None, None));
}

#[test]
fn a_pipe_clear_keeps_the_source_position_when_the_old_editors_page_leads() {
    for full_frames in [false, true] {
        let (requests, incoming) = mpsc::channel();
        let (outgoing, updates) = mpsc::channel();
        requests
            .send(Request::View {
                width: 200,
                height: 100,
                scale: 1.0,
                dark: false,
            })
            .unwrap();
        requests
            .send(Request::Text {
                text: text(50),
                base_dir: None,
            })
            .unwrap();
        requests.send(Request::Scroll { by: 500.0 }).unwrap();
        let worker = std::thread::spawn(move || {
            let mut last_line = 1.0;
            serve(incoming, |update| {
                let mut packet = Vec::new();
                write_pipe_update(&mut packet, update, full_frames, &mut last_line).unwrap();
                FAIL_PIXEL_COPY.set(true);
                outgoing.send(packet).is_ok()
            });
        });
        let receive = || {
            let packet = updates
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap();
            wire::read_update(&mut packet.as_slice()).unwrap().unwrap()
        };
        let frame = receive();
        requests
            .send(Request::Text {
                text: "# Document B".into(),
                base_dir: None,
            })
            .unwrap();
        let clear = receive();
        drop(requests);
        worker.join().unwrap();

        let (mut pixels, mut size) = (Vec::new(), (0, 0));
        // In the old editor, a successful apply supplies Some(update.line).
        // While the page leads, it then scrolls the source to that line minus one.
        let mut apply_while_page_leads = |u: &Update| {
            assert!(!u.is_ack());
            assert!(u.apply(&mut pixels, &mut size));
            f64::from(u.line) - 1.0
        };
        let previous_top = apply_while_page_leads(&frame);
        assert!(previous_top > 0.0);
        let clear_top = apply_while_page_leads(&clear);
        if full_frames {
            assert_eq!(clear.line, 0.0);
        } else {
            assert_eq!(clear_top, previous_top);
        }
        assert_eq!(size, (0, 0));
        assert_eq!(clear.page_line(), None);
        assert_eq!(clear.answers, 1);
    }
}

#[test]
fn a_failed_display_reservation_recovers_the_new_document_on_the_repeated_view() {
    let (requests, incoming) = mpsc::channel();
    let (outgoing, updates) = mpsc::channel();
    let (resume, first_sent) = mpsc::channel();
    requests
        .send(Request::View {
            width: 200,
            height: 100,
            scale: 1.0,
            dark: false,
        })
        .unwrap();
    requests
        .send(Request::Text {
            text: "# Document A".into(),
            base_dir: None,
        })
        .unwrap();
    let worker = std::thread::spawn(move || {
        let mut first = true;
        serve(incoming, |update| {
            let mut packet = Vec::new();
            wire::write_update(&mut packet, &update).unwrap();
            outgoing.send(packet).is_ok()
                && (!std::mem::take(&mut first) || first_sent.recv().is_ok())
        });
    });
    let receive = || {
        let packet = updates
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        wire::read_update(&mut packet.as_slice()).unwrap().unwrap()
    };
    let a = receive();
    let (mut display, mut size) = (Vec::new(), (0, 0));
    assert!(a.apply(&mut display, &mut size));

    let larger = Request::View {
        width: 320,
        height: 180,
        scale: 1.0,
        dark: false,
    };
    requests
        .send(Request::Text {
            text: "# Document B".into(),
            base_dir: None,
        })
        .unwrap();
    requests.send(larger.clone()).unwrap();
    resume.send(()).unwrap();
    let b = receive();
    assert_eq!(
        b.answers, 2,
        "the new document and size were handled together"
    );
    assert!(b.pixels.len() > display.capacity());
    assert!(!wire::without_reservation(
        wire::ReceiveBuffer::Display,
        || b.apply(&mut display, &mut size)
    ));
    assert_eq!(size, (200, 100));
    assert!(display.iter().all(|&pixel| pixel == 0));

    // mdedit clears its sent View after a failed apply and sends the same request again.
    requests.send(larger).unwrap();
    let retry = receive();
    drop(requests);
    worker.join().unwrap();
    assert_eq!(retry.answers, 1);
    assert_eq!(retry.band, None);
    assert_eq!(retry.shift, 0);
    let allocation = retry.pixels.as_ptr();
    assert!(wire::without_reservation(
        wire::ReceiveBuffer::Display,
        || { retry.apply_owned(&mut display, &mut size) }
    ));
    assert_eq!(size, (320, 180));
    assert_eq!(display, b.pixels);
    assert_eq!(display.as_ptr(), allocation);
}

#[test]
fn sustained_display_failure_blanks_the_display_and_gets_only_one_cached_replay() {
    let mut server = Server::new();
    let view = Request::View {
        width: 320,
        height: 180,
        scale: 1.0,
        dark: false,
    };
    server.apply(Request::Text {
        text: "# Document B".into(),
        base_dir: None,
    });
    server.apply(view.clone());
    let mut display = vec![71; 4];
    let mut size = (1, 1);
    for _ in 0..2 {
        let frame = server.frame().expect("the first frame or its one replay");
        assert_eq!(frame.band, None);
        assert!(!wire::without_reservation(
            wire::ReceiveBuffer::Display,
            || { frame.apply(&mut display, &mut size) }
        ));
        assert_eq!(display, [0; 4]);
        server.apply(view.clone());
    }
    for _ in 0..8 {
        assert!(
            server.frame().is_none(),
            "an exhausted retry is acknowledged"
        );
        server.apply(view.clone());
    }

    server.apply(Request::Text {
        text: "# Document C".into(),
        base_dir: None,
    });
    let new_frame = server.frame().expect("a different document redraws");
    server.apply(view);
    let replay = server.frame().expect("a new frame has its own retry");
    assert_eq!(replay.pixels, new_frame.pixels);
    assert!(replay.apply_owned(&mut display, &mut size));
    assert_eq!(size, (320, 180));
}

#[test]
fn a_distinct_out_of_range_view_that_clamps_to_the_same_geometry_is_acknowledged() {
    let mut server = Server::new();
    let oversized = |width| Request::View {
        width,
        height: 12,
        scale: 1.0,
        dark: false,
    };
    server.apply(Request::Text {
        text: "# Wide".into(),
        base_dir: None,
    });
    server.apply(oversized(wire::MAX_SIDE + 1));
    let frame = server.frame().unwrap();
    assert_eq!(frame.width, wire::MAX_SIDE);
    server.apply(oversized(wire::MAX_SIDE + 2));
    assert!(
        server.frame().is_none(),
        "only the exact original request means retry"
    );
    server.apply(oversized(wire::MAX_SIDE + 2));
    let replay = server.frame().expect("an exact repeat of the last request");
    assert_eq!(replay.band, None);
    assert_eq!(replay.pixels, frame.pixels);
}

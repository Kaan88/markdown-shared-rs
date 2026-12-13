//! The editor's display-buffer retry through the preview server and wire.

use super::*;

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

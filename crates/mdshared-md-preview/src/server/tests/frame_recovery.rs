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
    assert_eq!(display, a.pixels);

    // mdedit clears its sent View after a failed apply and sends the same request again.
    requests.send(larger).unwrap();
    let retry = receive();
    drop(requests);
    worker.join().unwrap();
    assert_eq!(retry.answers, 1);
    assert_eq!(retry.band, None);
    assert_eq!(retry.shift, 0);
    assert!(retry.apply(&mut display, &mut size));
    assert_eq!(size, (320, 180));
    assert_eq!(display, b.pixels);
}

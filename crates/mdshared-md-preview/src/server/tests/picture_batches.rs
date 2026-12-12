//! Requests that share a preview batch and the picture answer they leave.

use super::{LIST_PICTURE, picture_folder, red_box, shown_in, text};
use crate::server::{Server, serve};
use crate::wire::{Pointer, Request, Update};
use std::sync::mpsc;

/// The origin and size of the picture as drawn on this pane.
fn picture_box(s: &mut Server) -> (u32, u32, u32, u32) {
    s.whole = true;
    s.dirty = true;
    let frame = s.frame().unwrap();
    red_box(&frame.pixels, frame.width)
}

fn a_click_followed_by(dir: &std::path::Path, next: Request) -> Update {
    let (x, y, w, h) = picture_box(&mut shown_in(LIST_PICTURE, dir, Some((true, true))));
    let (tx, rx) = mpsc::channel();
    for req in [
        Request::View {
            width: 900,
            height: 700,
            scale: 1.0,
            dark: false,
        },
        Request::Text {
            text: LIST_PICTURE.to_owned(),
            base_dir: Some(dir.to_path_buf()),
        },
        Request::Pictures {
            cap: true,
            open: true,
        },
        Request::Press {
            x: (x + w / 2) as f32,
            y: (y + h / 2) as f32,
            clicks: 1,
        },
        Request::Release,
        next,
    ] {
        tx.send(req).unwrap();
    }
    drop(tx);
    let mut update = None;
    serve(rx, |u| {
        assert!(update.replace(u).is_none(), "one batch");
        true
    });
    let update = update.unwrap();
    assert_eq!(update.answers, 6);
    update
}

#[test]
fn new_text_in_the_same_batch_discards_a_clicked_picture() {
    let dir = picture_folder("replace-text", 480, 240);
    let update = a_click_followed_by(
        &dir,
        Request::Text {
            text: "A different document.".to_owned(),
            base_dir: None,
        },
    );
    let _ = std::fs::remove_dir_all(&dir);
    assert!(update.picture.is_none(), "the picture was in the old text");
}

#[test]
fn turning_off_picture_opening_in_the_same_batch_discards_a_clicked_picture() {
    let dir = picture_folder("disable-open", 480, 240);
    let update = a_click_followed_by(
        &dir,
        Request::Pictures {
            cap: true,
            open: false,
        },
    );
    let _ = std::fs::remove_dir_all(&dir);
    assert!(update.picture.is_none(), "picture opening was turned off");
}

#[test]
fn clicking_text_later_in_the_batch_discards_a_clicked_picture() {
    let dir = picture_folder("text-click", 480, 240);
    let mut s = shown_in(LIST_PICTURE, &dir, Some((true, true)));
    let (left, top, _, _) = picture_box(&mut s);
    let x = (left + 40) as f32;
    let text_y = (0..top)
        .rev()
        .find(|&y| s.pointer_at(x, y as f32) == Pointer::Text)
        .expect("text above the picture");
    for y in [top + 40, text_y] {
        s.apply(Request::Press {
            x,
            y: y as f32,
            clicks: 1,
        });
        s.apply(Request::Release);
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(s.take_picture().is_none(), "the last click was on text");
}

#[test]
fn a_drag_across_a_floated_picture_at_one_text_offset_opens_nothing() {
    let dir = picture_folder("float-drag", 200, 100);
    let mut s = shown_in(
        "<img src=\"shot.png\" align=\"left\">\n\nText beside the picture.\n",
        &dir,
        Some((false, true)),
    );
    let (x, y, w, h) = picture_box(&mut s);
    let (start, end, y) = ((x + w / 4) as f32, (x + w / 2) as f32, (y + h / 2) as f32);
    let offset = s.offset_at(start, y).unwrap().1;
    assert_eq!(s.offset_at(end, y).unwrap().1, offset);
    let press = Request::Press {
        x: start,
        y,
        clicks: 1,
    };
    s.apply(press.clone());
    s.apply(Request::Drag { x: start, y });
    s.apply(Request::Release);
    assert!(s.take_picture().is_some(), "the pointer stayed still");

    s.apply(press);
    s.apply(Request::Drag { x: end, y });
    s.apply(Request::Drag { x: start, y });
    s.apply(Request::Release);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        s.take_picture().is_none(),
        "the pointer moved then came back"
    );
}

#[test]
fn block_at_after_a_cap_toggle_agrees_with_the_drawn_capped_block() {
    let dir = picture_folder("cap-block-at", 800, 300);
    let text = format!("{LIST_PICTURE}\n{}", text(50));
    let mut s = shown_in(&text, &dir, None);
    let mut capped = shown_in(&text, &dir, Some((true, false)));
    let y = capped.renderer.page_layout().unwrap().blocks()[1].y + 2.0;
    let block_at = Request::BlockAt { x: 200.0, y };
    capped.apply(block_at.clone());
    s.apply(block_at.clone());
    let expected = capped.take_block().unwrap().unwrap();
    assert_ne!(s.take_block().unwrap().unwrap().first, expected.first);

    s.apply(Request::Pictures {
        cap: true,
        open: false,
    });
    s.apply(block_at);
    assert_eq!(s.take_block(), Some(Some(expected)));
    s.apply(Request::BlockOfLine {
        line: expected.first,
    });
    let by_line = s.take_block().unwrap().unwrap();
    assert_eq!(
        (by_line.first, by_line.next, by_line.at),
        (expected.first, expected.next, None)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn aligning_after_a_cap_toggle_uses_the_capped_height_before_the_next_frame() {
    let dir = picture_folder("cap-align", 800, 300);
    let text = format!("{LIST_PICTURE}\n{}", text(50));
    let mut s = shown_in(&text, &dir, None);
    let mut capped = shown_in(&text, &dir, Some((true, false)));
    let align = Request::Align {
        line: 7.5,
        tail: 70.0,
        end: 80.0,
    };
    capped.apply(align.clone());
    s.apply(align.clone());
    assert_ne!(s.top, capped.top, "the picture's height changes alignment");
    s.top = 0.0;

    s.apply(Request::Pictures {
        cap: true,
        open: false,
    });
    s.apply(align);
    assert_eq!(s.top, capped.top);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn repeated_cap_toggles_keep_the_measurements_of_unrelated_blocks() {
    let dir = picture_folder("cap-estimates", 800, 300);
    let text = format!("{LIST_PICTURE}\n{}", text(50));
    let mut s = shown_in(&text, &dir, None);
    let estimated = s.renderer.page_layout().unwrap().estimated_blocks();
    for cap in [true, false, true, false] {
        s.apply(Request::Pictures { cap, open: false });
        assert!(s.renderer.page_layout().unwrap().estimated_blocks() <= estimated + 1);
        s.frame().unwrap();
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_task_click_discards_a_picture_answer_in_the_same_batch() {
    let dir = picture_folder("task-after-picture", 800, 300);
    let text = format!("- [ ] a task\n\n{LIST_PICTURE}");
    let mut s = shown_in(&text, &dir, Some((true, true)));
    let (x, y, _, _) = picture_box(&mut s);
    let task = (0..y)
        .step_by(3)
        .flat_map(|y| (0..x).step_by(3).map(move |x| (x as f32, y as f32)))
        .find(|&(x, y)| s.task_at(x, y).is_some())
        .expect("a checkbox above and left of the picture");
    s.apply(Request::Press {
        x: (x + 40) as f32,
        y: (y + 40) as f32,
        clicks: 1,
    });
    s.apply(Request::Release);
    assert!(s.picture.is_some(), "the picture is pending");

    s.apply(Request::Press {
        x: task.0,
        y: task.1,
        clicks: 1,
    });
    s.apply(Request::Release);
    assert_eq!(s.take_task(), Some((3, true)));
    assert!(s.take_picture().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_picture_press_cannot_open_a_picture_after_the_cap_moves_it() {
    let dir = picture_folder("cap-between-press-and-release", 800, 300);
    let mut s = shown_in(LIST_PICTURE, &dir, Some((false, true)));
    let (x, y, w, _) = picture_box(&mut s);
    let (x, y) = ((x + w - 10) as f32, (y + 40) as f32);
    assert!(s.picture_at(x, y).is_some());
    s.apply(Request::Press { x, y, clicks: 1 });
    s.apply(Request::Pictures {
        cap: true,
        open: true,
    });
    s.apply(Request::Release);
    assert!(s.take_picture().is_none());
    picture_box(&mut s);
    assert!(s.picture_at(x, y).is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn picture_clicks_share_the_decoded_pixels_until_the_last_click_is_answered() {
    use std::rc::Rc;

    let dir = picture_folder("coalesce-clicks", 800, 400);
    let mut s = shown_in(LIST_PICTURE, &dir, Some((true, true)));
    let (x, y, _, _) = picture_box(&mut s);
    let (x, y) = ((x + 40) as f32, (y + 40) as f32);
    let hit = s.picture_at(x, y).unwrap();
    assert!(hit.capped);
    let image = s.renderer.image_pixels(hit.id).unwrap();
    let owners = Rc::strong_count(&image);
    let press = Request::Press { x, y, clicks: 1 };
    s.apply(press.clone());
    s.apply(Request::Release);
    let first = Rc::strong_count(&image);

    s.apply(Request::Pictures {
        cap: false,
        open: true,
    });
    assert!(!s.picture_at(x, y).unwrap().capped);
    s.apply(press);
    s.apply(Request::Release);
    let second = Rc::strong_count(&image);
    let reply = s.take_picture().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!reply.capped, "the last click wins");
    assert_eq!(&reply.rgba[..4], &[200, 30, 40, 255]);
    assert_eq!(
        (first, second, Rc::strong_count(&image)),
        (owners + 1, owners + 1, owners)
    );
}

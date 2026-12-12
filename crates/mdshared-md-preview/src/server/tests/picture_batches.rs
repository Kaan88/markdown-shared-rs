//! Requests that share a preview batch and the picture answer they leave.

use super::{LIST_PICTURE, picture_folder, red_box, shown_in, text};
use crate::server::{Server, serve};
use crate::wire::{Pointer, Request, Update};
use std::sync::mpsc;

#[test]
fn a_text_click_still_supersedes_an_earlier_picture_when_the_cap_changes() {
    let dir = picture_folder("text-click-across-cap", 800, 300);
    let mut s = shown_in(LIST_PICTURE, &dir, Some((false, true)));
    let (x, y, _, _) = picture_box(&mut s);
    let x = (x + 40) as f32;
    let text_y = (0..y)
        .rev()
        .find(|&y| s.pointer_at(x, y as f32) == Pointer::Text)
        .unwrap() as f32;
    s.apply(Request::Press {
        x,
        y: (y + 40) as f32,
        clicks: 1,
    });
    s.apply(Request::Release);
    assert!(s.picture.is_some());
    s.apply(Request::Press {
        x,
        y: text_y,
        clicks: 1,
    });
    s.apply(Request::Pictures {
        cap: true,
        open: true,
    });
    s.apply(Request::Release);
    assert!(s.take_picture().is_none());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_block_query_after_scrolling_in_the_next_batch_matches_the_drawn_destination() {
    let dir = picture_folder("cap-scroll-query", 800, 300);
    let document = format!("{}\n{LIST_PICTURE}\n{}", text(45), text(20));
    let mut s = shown_in(&document, &dir, Some((true, false)));
    let mut fresh = shown_in(&document, &dir, Some((true, false)));
    let list = 45;
    let top = fresh.renderer.page_layout().unwrap().blocks()[list].y;
    fresh.apply(Request::Scroll { by: top });
    fresh.frame().unwrap();
    let following = fresh.renderer.page_layout().unwrap().blocks()[list + 1];
    let block_at = Request::BlockAt {
        x: 200.0,
        y: following.y + 2.0 - fresh.top,
    };
    fresh.apply(block_at.clone());
    let expected = fresh.take_block().unwrap().unwrap();
    assert_eq!(expected.first, 96);

    s.apply(Request::Scroll { by: top });
    s.apply(block_at);
    assert_eq!(s.take_block(), Some(Some(expected)));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_first_press_after_a_resize_ticks_the_box_in_the_new_layout() {
    let dir = picture_folder("resize-task-hit", 800, 100);
    let document = "![short picture](shot.png)\n\n- [ ] the task\n\nA paragraph here.";
    let view = Request::View {
        width: 570,
        height: 700,
        scale: 1.0,
        dark: false,
    };
    let mut fresh = shown_in(document, &dir, Some((false, true)));
    fresh.apply(view.clone());
    fresh.frame().unwrap();
    let (x, y) = (0..350)
        .step_by(3)
        .flat_map(|y| (0..250).step_by(3).map(move |x| (x as f32, y as f32)))
        .find(|&(x, y)| fresh.task_at(x, y).is_some())
        .expect("the task box");
    let press = Request::Press { x, y, clicks: 1 };
    fresh.apply(press.clone());
    let expected = fresh.take_task().unwrap();

    let mut s = shown_in(document, &dir, Some((false, true)));
    s.apply(view);
    s.apply(press);
    assert_eq!(s.take_task(), Some(expected));
    assert!(s.selection.is_none());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_selection_and_frame_in_an_update_use_the_same_measured_page() {
    let dir = picture_folder("cap-selection-before-frame", 800, 300);
    let document = format!("{}\n{LIST_PICTURE}\n{}", text(40), text(10));
    let requests = [
        Request::View {
            width: 900,
            height: 220,
            scale: 1.0,
            dark: false,
        },
        Request::Pictures {
            cap: true,
            open: true,
        },
        Request::Text {
            text: document,
            base_dir: Some(dir.clone()),
        },
        Request::SelectAll,
    ];
    let mut fresh = Server::new();
    for request in requests.clone() {
        fresh.apply(request);
    }
    let expected_selection = fresh.selection_answer(false).0;
    let expected = fresh.frame().unwrap();

    let (tx, rx) = mpsc::channel();
    for request in requests {
        tx.send(request).unwrap();
    }
    drop(tx);
    serve(rx, |update| {
        assert_eq!(update.total, expected.total);
        assert_eq!(update.selection, expected_selection);
        false
    });
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn align_settles_the_destination_it_finally_reports() {
    let dir = picture_folder("cap-align-destination", 800, 50);
    let document = (0..18)
        .map(|i| {
            let name = format!("shot{i}.png");
            std::fs::copy(dir.join("shot.png"), dir.join(&name)).unwrap();
            let picture = LIST_PICTURE.replace("shot.png", &name);
            format!("{}\n{picture}\n", text(2))
        })
        .collect::<String>();
    for line in (17..140).step_by(4).map(|line| line as f32) {
        let mut s = shown_in(&document, &dir, Some((true, false)));
        s.apply(Request::View {
            width: 900,
            height: 95,
            scale: 1.0,
            dark: false,
        });
        s.frame().unwrap();
        s.apply(Request::Pictures {
            cap: false,
            open: false,
        });
        s.apply(Request::Align {
            line,
            tail: 1.0,
            end: 146.0,
        });
        let page = s.renderer.page_layout().unwrap();
        let before = (s.top, page.total_height(), page.generation());
        let drawn = s.frame().unwrap();
        assert_eq!(
            (
                drawn.top,
                drawn.total,
                s.renderer.page_layout().unwrap().generation()
            ),
            before,
            "line {line}"
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn picture_multi_clicks_copy_only_text_from_the_pictures_block() {
    let dir = picture_folder("picture-multi-click", 64, 48);
    for (markdown, copied) in [
        ("![shot](shot.png)\n\nFollowing words.\n", ["", ""]),
        ("- ![shot](shot.png)\n- Following words.\n", ["", ""]),
        (
            "Own words![shot](shot.png)\n\nFollowing words.\n",
            ["words", "Own words"],
        ),
    ] {
        for (open, clicks) in [(false, 2), (false, 3), (true, 2), (true, 3)] {
            let mut s = shown_in(markdown, &dir, Some((false, open)));
            let (x, y, w, h) = picture_box(&mut s);
            s.apply(Request::Press {
                x: (x + w - 2) as f32,
                y: (y + h / 2) as f32,
                clicks,
            });
            let expected = copied[(clicks - 2) as usize];
            assert_eq!(super::copy(&mut s), expected, "after press: {markdown}");
            s.apply(Request::Release);
            assert_eq!(super::copy(&mut s), expected, "after release: {markdown}");
            assert!(s.take_picture().is_none());
        }
    }
}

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
fn requests_after_a_cap_toggle_see_the_layout_before_the_next_frame() {
    let dir = picture_folder("cap-queries", 800, 400);
    let text = format!("{LIST_PICTURE}\n{}", text(50));
    let mut s = shown_in(&text, &dir, None);
    let y = s.renderer.page_layout().unwrap().blocks()[0].y + 2.0;
    s.apply(Request::Pictures {
        cap: true,
        open: false,
    });
    s.apply(Request::BlockAt { x: 200.0, y });
    let at = s.take_block().flatten();
    s.apply(Request::BlockOfLine { line: 3 });
    let of_line = s.take_block().flatten();
    s.apply(Request::Align {
        line: 40.0,
        tail: 70.0,
        end: 80.0,
    });
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        (at.map(|b| b.first), of_line.map(|b| b.first), s.top > 0.0),
        (Some(1), Some(1), true)
    );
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

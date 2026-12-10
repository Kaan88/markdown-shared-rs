//! Tests of the layers' runner ([`Books`]) against a system that only records: which calls a
//! frame makes, and what follows when one of them fails or the device is lost. No window and
//! no device is made here.

use std::cell::RefCell;

use crate::platform::layers::{Result as SysResult, failure};
use mdshared_text::Bitmap;

use super::*;

const G: Rgb = [40, 40, 40];
const WINDOW: (isize, (u32, u32)) = (1, (40, 24));
const ALL: [DevRect; 1] = [(0, 0, 40, 24)];

/// What the recording system was asked and how it is to answer.
#[derive(Default)]
struct World {
    /// Every call, by name, in order.
    calls: Vec<&'static str>,
    /// The call that fails, if any.
    fail: Option<&'static str>,
    /// What `lost` answers.
    lost: bool,
    /// Targets kept alive and not yet dropped.
    kept: usize,
}

thread_local! {
    static WORLD: RefCell<World> = RefCell::new(World::default());
}

fn world<R>(f: impl FnOnce(&mut World) -> R) -> R {
    WORLD.with(|w| f(&mut w.borrow_mut()))
}

/// Records the call and answers as the world says.
fn call(name: &'static str) -> SysResult<()> {
    world(|w| {
        w.calls.push(name);
        if w.fail == Some(name) {
            Err(failure())
        } else {
            Ok(())
        }
    })
}

fn count(name: &str) -> usize {
    world(|w| w.calls.iter().filter(|c| **c == name).count())
}

fn forget_calls() {
    world(|w| w.calls.clear());
}

struct Fake;

struct FakeKept;

impl Drop for FakeKept {
    fn drop(&mut self) {
        world(|w| w.kept -= 1);
    }
}

impl System for Fake {
    type Visuals = ();
    type Kept = FakeKept;
    fn make(_: isize, _: (u32, u32), _: bool) -> SysResult<Self> {
        call("make").map(|()| Fake)
    }
    fn warp(&self) -> bool {
        false
    }
    fn lost(&self) -> bool {
        world(|w| {
            w.calls.push("lost");
            w.lost
        })
    }
    fn add(&self) -> SysResult<()> {
        call("add")
    }
    fn remove(&self, (): &()) -> SysResult<()> {
        call("remove")
    }
    fn place(&self, (): &(), _: Option<WideRect>) -> SysResult<()> {
        call("place")
    }
    fn raw_target(&self, (): &()) -> (*mut std::ffi::c_void, *mut std::ffi::c_void) {
        (std::ptr::null_mut(), std::ptr::null_mut())
    }
    fn keep(&self, (): &()) -> FakeKept {
        world(|w| w.kept += 1);
        FakeKept
    }
    fn resize_front(&mut self, _: (u32, u32)) -> SysResult<()> {
        call("resize")
    }
    fn upload(&self, _: DevRect, _: &[u32]) -> SysResult<()> {
        call("upload")
    }
    fn upload_bytes(&self, _: DevRect, _: &[u8], _: u32) -> SysResult<()> {
        call("upload_bytes")
    }
    fn trim(&self, _: &[DevRect]) -> SysResult<()> {
        call("trim")
    }
    fn commit(&self) -> SysResult<()> {
        call("commit")
    }
}

/// A 40 x 24 frame, all of it something drawn over the slots (so every block is written).
fn frame() -> Bitmap {
    let mut bmp = Bitmap::new(40, 24);
    bmp.clear([200, 200, 200]);
    bmp
}

/// Two placed layers after their first frame, with the world's record emptied.
fn two() -> (Books<Fake>, [LayerId; 2]) {
    world(|w| *w = World::default());
    let mut books = Books::<Fake>::new(false);
    let a = books.create(WINDOW.0, WINDOW.1).expect("a");
    let b = books.create(WINDOW.0, WINDOW.1).expect("b");
    books.place(a, (2, 2, 18, 20), G).expect("placed");
    books.place(b, (22, 2, 38, 20), G).expect("placed");
    let after = books.after_present(WINDOW.0, 1, &frame(), &ALL, true);
    assert_eq!(after, After::default());
    assert!(books.last().is_some_and(|f| f.committed));
    forget_calls();
    (books, [a, b])
}

fn down(books: &Books<Fake>, id: LayerId) -> bool {
    matches!(books.target(id), Err(LayerError::Failed(_)))
}

#[test]
fn a_removal_that_goes_through_keeps_the_other_layers_up() {
    let (mut books, [a, b]) = two();
    assert_eq!(books.remove(a, Some(WINDOW)), Some(false));
    assert_eq!(world(|w| w.calls.clone()), ["remove", "trim", "commit"]);
    assert!(books.target(b).is_ok());
    assert_eq!(books.target(a), Err(LayerError::UnknownLayer));
    assert_eq!(books.remove(a, Some(WINDOW)), None, "gone already");
}

#[test]
fn a_removal_whose_call_fails_takes_the_layers_down_and_says_so() {
    for failing in ["remove", "trim", "commit"] {
        let (mut books, [a, b]) = two();
        let before = books.target(b).expect("up").generation;
        world(|w| w.fail = Some(failing));
        assert_eq!(
            books.remove(a, Some(WINDOW)),
            Some(true),
            "{failing} failed: the application is to be told"
        );
        // Not a lost device: nothing is made again by itself, and nothing is asked of the
        // system by the frames that follow.
        assert!(down(&books, b), "{failing}");
        assert_eq!(count("make"), 0, "{failing}");
        forget_calls();
        assert_eq!(
            books.after_present(WINDOW.0, 2, &frame(), &ALL, true),
            After::default()
        );
        assert!(world(|w| w.calls.is_empty()), "{failing}");
        // The application asks, and the layer that is left comes back with a new target.
        world(|w| w.fail = None);
        books.rebuild(WINDOW.0, WINDOW.1).expect("made again");
        assert!(books.target(b).expect("up").generation > before);
        assert_eq!(books.target(a), Err(LayerError::UnknownLayer));
    }
}

#[test]
fn a_removal_that_fails_on_a_lost_device_makes_the_device_again() {
    let (mut books, [a, b]) = two();
    world(|w| {
        w.fail = Some("commit");
        w.lost = true;
    });
    assert_eq!(books.remove(a, Some(WINDOW)), Some(true));
    assert_eq!(count("make"), 1);
    assert!(books.target(b).is_ok());
    // the first books go before `two` starts the stand-in's counts again, or what they keep
    // would be counted off a fresh world when they drop at the end
    drop(books);
    // With no window to make it on, the layers stay down.
    let (mut books, [a, b]) = two();
    world(|w| {
        w.fail = Some("commit");
        w.lost = true;
    });
    assert_eq!(books.remove(a, None), Some(true));
    assert_eq!(count("make"), 0);
    assert!(down(&books, b));
}

#[test]
fn a_frame_that_changes_nothing_a_layer_shows_makes_no_system_call() {
    let (mut books, _) = two();
    // Nothing drawn, and something drawn beside the slots.
    for presented in [&[][..], &[(0, 0, 40, 2)][..]] {
        let after = books.after_present(WINDOW.0, 2, &frame(), presented, true);
        assert_eq!(after, After::default());
        assert!(
            books
                .last()
                .is_some_and(|f| !f.committed && f.uploaded == 0)
        );
    }
    assert!(
        world(|w| w.calls.is_empty()),
        "{:?}",
        world(|w| w.calls.clone())
    );
    // A frame that draws over a slot asks after the device first, then works.
    books.after_present(WINDOW.0, 3, &frame(), &ALL, true);
    assert_eq!(
        world(|w| w.calls.clone()),
        ["lost", "upload", "upload", "commit"]
    );
}

#[test]
fn a_lost_device_is_made_again_in_the_frame_that_finds_it_and_the_frame_is_carried_out() {
    let (mut books, [a, _]) = two();
    let before = books.target(a).expect("up").generation;
    world(|w| w.lost = true);
    let after = books.after_present(WINDOW.0, 2, &frame(), &ALL, true);
    assert!(after.reset);
    assert_eq!(count("make"), 1);
    assert_eq!(books.target(a).expect("up").generation, before + 1);
    // Made again, both layers given their visuals and placed, and the frame's blocks written.
    assert_eq!(count("add"), 2);
    assert_eq!(count("place"), 2);
    assert_eq!(count("upload"), 2);
    assert_eq!(count("commit"), 1);
}

#[test]
fn a_device_that_is_lost_again_every_frame_is_made_again_a_few_times_and_then_left_down() {
    let (mut books, [a, _]) = two();
    world(|w| w.lost = true);
    let mut resets = 0;
    for frame_no in 0..10 {
        // Each reset has the host draw the whole window again.
        let after = books.after_present(WINDOW.0, frame_no, &frame(), &ALL, true);
        resets += usize::from(after.reset);
    }
    assert_eq!(count("make"), usize::from(LOST_IN_A_ROW));
    assert_eq!(
        resets,
        usize::from(LOST_IN_A_ROW) + 1,
        "the last one took them down"
    );
    assert!(down(&books, a));
    // Down, the frames ask nothing.
    forget_calls();
    books.after_present(WINDOW.0, 11, &frame(), &ALL, true);
    assert!(world(|w| w.calls.is_empty()));
    // The application asks: one more try, and with a device that holds the count starts again.
    world(|w| w.lost = false);
    books.rebuild(WINDOW.0, WINDOW.1).expect("made again");
    assert!(books.target(a).is_ok());
    assert_eq!(books.lost_run, 0);
    // A device lost now and then, with good frames between, is made again every time.
    for round in 0..6 {
        world(|w| w.lost = true);
        // The frame that finds it lost makes it again; the world's next device is sound.
        let lost_frame = books.after_present(WINDOW.0, 20 + round, &frame(), &ALL, true);
        assert!(lost_frame.reset);
        world(|w| w.lost = false);
        let good = books.after_present(WINDOW.0, 40 + round, &frame(), &ALL, true);
        assert!(!good.reset);
        assert!(books.target(a).is_ok(), "round {round}");
    }
}

#[test]
fn the_most_layers_is_checked_before_anything_is_asked_of_the_system() {
    world(|w| *w = World::default());
    let mut books = Books::<Fake>::new(false);
    for _ in 0..crate::host::layers::MAX_LAYERS {
        books.create(WINDOW.0, WINDOW.1).expect("room");
    }
    forget_calls();
    assert_eq!(
        books.create(WINDOW.0, WINDOW.1),
        Err(LayerError::TooManyLayers)
    );
    assert!(
        world(|w| w.calls.is_empty()),
        "{:?}",
        world(|w| w.calls.clone())
    );
}

#[test]
fn what_the_targets_point_at_is_kept_until_the_application_has_been_told() {
    let (mut books, _) = two();
    // An asked-for rebuild: the two old targets outlive it.
    books.rebuild(WINDOW.0, WINDOW.1).expect("made again");
    assert_eq!(world(|w| w.kept), 2);
    // A failure before the application was told adds to them.
    world(|w| w.fail = Some("upload"));
    let after = books.after_present(WINDOW.0, 2, &frame(), &ALL, true);
    assert!(after.reset);
    assert_eq!(world(|w| w.kept), 4);
    // `Event::LayersRebuilt` has been delivered.
    books.released();
    assert_eq!(world(|w| w.kept), 0);
    // And nothing is leaked when the host ends untold.
    let (mut books, _) = two();
    books.rebuild(WINDOW.0, WINDOW.1).expect("made again");
    assert_eq!(world(|w| w.kept), 2);
    drop(books);
    assert_eq!(world(|w| w.kept), 0);
}

#[test]
fn a_press_with_no_place_seen_for_the_pointer_is_not_the_content_s() {
    let (books, _) = two();
    // The frame as a draw leaves it: the first slot's ground, nothing drawn over it.
    let mut bmp = frame();
    for px in bmp.pixels.as_chunks_mut::<4>().0 {
        *px = [G[2], G[1], G[0], 0];
    }
    assert!(books.open_at(&bmp, Some((5, 5))));
    assert!(!books.open_at(&bmp, None));
    assert!(!books.open_at(&bmp, Some((20, 5))), "between the slots");
}

#[test]
fn the_open_ground_of_a_slot_is_where_the_presented_frame_drew_nothing_over_it() {
    // The runner the Windows and macOS routes share notes it from the blocks it keys.
    world(|w| *w = World::default());
    let mut books = Books::<Fake>::new(false);
    let a = books.create(WINDOW.0, WINDOW.1).expect("a");
    books.place(a, (2, 2, 18, 20), G).expect("placed");
    // Open everywhere but a block of the toolkit's over the slot's top-left corner.
    let mut bmp = Bitmap::new(40, 24);
    for y in 2..8usize {
        for x in 2..10usize {
            let i = (y * 40 + x) * 4;
            bmp.pixels[i..i + 4].copy_from_slice(&[9, 9, 9, 255]);
        }
    }
    books.after_present(WINDOW.0, 1, &bmp, &ALL, true);
    assert_eq!(books.open_layer_at(12, 12), Some((a, (2, 2, 18, 20))));
    assert_eq!(books.open_layer_at(17, 19), Some((a, (2, 2, 18, 20))));
    // Under the toolkit's block, off the slot, past its far edges, before its corner: none.
    for (x, y) in [
        (4, 4),
        (9, 7),
        (30, 12),
        (18, 12),
        (12, 20),
        (1, 1),
        (-1, 5),
    ] {
        assert_eq!(books.open_layer_at(x, y), None, "{x},{y}");
    }
    // The block taken away in a later frame opens the ground under it.
    books.after_present(WINDOW.0, 2, &Bitmap::new(40, 24), &ALL, true);
    assert_eq!(books.open_layer_at(4, 4), Some((a, (2, 2, 18, 20))));
}

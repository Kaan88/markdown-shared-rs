//! What the macOS backend decides without asking the system: the size of the icon in the menu
//! bar, the rows of its menu and what a press of the pointer on it does. Plain functions of
//! plain values, built and tested on every system; `mac.rs` only hands their answers to AppKit.

use mdshared_text::image::Image;

use super::{Entry, Event};

/// The icon's height in the menu bar, in points.
pub(super) const HEIGHT: u32 = 18;
/// The widest an icon may be, in points: a wider picture is shrunk to this, and is then lower
/// than [`HEIGHT`].
pub(super) const MAX_WIDTH: u32 = 2 * HEIGHT;

/// The size in points of a `width` by `height` picture in the menu bar: [`HEIGHT`] high with its
/// shape kept, or [`MAX_WIDTH`] wide when that would be wider. `None` for a zero side.
pub(super) fn points(width: u32, height: u32) -> Option<(u32, u32)> {
    if width == 0 || height == 0 {
        return None;
    }
    let (w, h) = (u64::from(width), u64::from(height));
    let at_full_height = (w * u64::from(HEIGHT) + h / 2) / h;
    if at_full_height <= u64::from(MAX_WIDTH) {
        Some((at_full_height.max(1) as u32, HEIGHT))
    } else {
        let low = (h * u64::from(MAX_WIDTH) + w / 2) / w;
        Some((MAX_WIDTH, low.clamp(1, u64::from(HEIGHT)) as u32))
    }
}

/// The icon as the menu bar takes it: its size in points, and the picture resampled to that
/// size for a screen of one pixel a point and for one of two (a Retina screen). `None` for a
/// picture with a zero side or whose pixels do not match its size.
pub(super) fn pictures(image: &Image) -> Option<((u32, u32), [Image; 2])> {
    from_sizes(std::slice::from_ref(image))
}

/// [`pictures`] of one picture drawn at several sizes: the size in points is the largest one's,
/// and each screen's picture is resampled from the smallest that is at least as large as it
/// needs, or else from the largest, so a picture given at exactly that size is used as it is.
/// A picture with a zero side or whose pixels do not match its size is passed over; `None` when
/// none is left.
pub(super) fn from_sizes(images: &[Image]) -> Option<((u32, u32), [Image; 2])> {
    let area = |i: &Image| u64::from(i.width) * u64::from(i.height);
    let whole = |i: &&Image| area(i) > 0 && i.rgba.len() as u64 == area(i).saturating_mul(4);
    let largest = images.iter().filter(whole).max_by_key(|i| area(i))?;
    let (w, h) = points(largest.width, largest.height)?;
    let at = |tw: u32, th: u32| {
        images
            .iter()
            .filter(whole)
            .filter(|i| i.width >= tw && i.height >= th)
            .min_by_key(|i| area(i))
            .unwrap_or(largest)
            .scaled(tw, th)
    };
    Some(((w, h), [at(w, h)?, at(2 * w, 2 * h)?]))
}

/// A row of the menu as an `NSMenu` takes it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) enum Row {
    Separator,
    Item {
        /// The application's id, kept as the menu item's tag.
        tag: u32,
        /// The label without the access mark: a Mac's menus have no access keys.
        title: String,
        /// The item's hint, shown as its tooltip: a menu item has no free text at its right
        /// but a real key equivalent, which a hint is not.
        tooltip: Option<String>,
        enabled: bool,
        /// Whether the item has its check mark.
        on: bool,
    },
}

/// The rows of `entries`, in order.
pub(super) fn rows(entries: &[Entry]) -> Vec<Row> {
    entries
        .iter()
        .map(|e| match e {
            Entry::Separator => Row::Separator,
            Entry::Item {
                id,
                text,
                hint,
                enabled,
                checked,
                ..
            } => Row::Item {
                tag: *id,
                title: text.clone(),
                tooltip: (!hint.is_empty()).then(|| hint.clone()),
                enabled: *enabled,
                on: *checked == Some(true),
            },
        })
        .collect()
}

/// Which button of the pointer pressed the icon.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Press {
    Primary,
    Secondary,
    Other,
    /// No pointer at all: the keyboard or an assistive program pressed the icon.
    NoPointer,
}

/// What a press does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Answer {
    Report(Event),
    OpenMenu,
}

/// What a press of the icon does, as on the other systems: the primary button is
/// [`Event::Clicked`], the secondary button (a right click, a two-finger tap) or the primary
/// one with Control held opens the menu, any other button is [`Event::MiddleClicked`], and a
/// press without a pointer is [`Event::Clicked`].
pub(super) fn answer(press: Press, control: bool) -> Answer {
    match press {
        Press::Primary if control => Answer::OpenMenu,
        Press::Primary | Press::NoPointer => Answer::Report(Event::Clicked),
        Press::Secondary => Answer::OpenMenu,
        Press::Other => Answer::Report(Event::MiddleClicked),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::Item;

    #[test]
    fn the_icon_is_eighteen_points_high_with_its_shape_kept() {
        for side in [1, 16, 18, 32, 36, 512, u32::MAX] {
            assert_eq!(points(side, side), Some((18, 18)));
        }
        assert_eq!(points(48, 32), Some((27, 18)));
        assert_eq!(points(16, 32), Some((9, 18)));
        assert_eq!(points(1, 1000), Some((1, 18)));
        // Wider than two to one: shrunk to the widest, and lower.
        assert_eq!(points(128, 32), Some((36, 9)));
        assert_eq!(points(u32::MAX, 1), Some((36, 1)));
        assert_eq!(points(0, 5), None);
        assert_eq!(points(5, 0), None);
    }

    #[test]
    fn the_icon_is_resampled_for_one_and_two_pixels_a_point() {
        let red = Image::new(32, 32, [255, 0, 0, 255].repeat(32 * 32)).unwrap();
        let (size, [one, two]) = pictures(&red).unwrap();
        assert_eq!(size, (18, 18));
        assert_eq!((one.width, one.height), (18, 18));
        assert_eq!((two.width, two.height), (36, 36));
        assert_eq!(one.pixel(9, 9), Some([255, 0, 0, 255]));
        assert_eq!(two.pixel(35, 35), Some([255, 0, 0, 255]));
    }

    #[test]
    fn a_glyph_given_at_both_sizes_is_used_as_it_is_in_either_order() {
        let solid = |side: u32, alpha: u8| {
            let rgba = [0, 0, 0, alpha].repeat((side * side) as usize);
            Image::new(side, side, rgba).unwrap()
        };
        let (one, two) = (solid(18, 40), solid(36, 200));
        for list in [[one.clone(), two.clone()], [two.clone(), one.clone()]] {
            let (size, [a, b]) = from_sizes(&list).unwrap();
            assert_eq!(size, (18, 18));
            assert_eq!((&a.rgba, &b.rgba), (&one.rgba, &two.rgba));
        }
        // Between the two sizes: both screens are drawn from the next one up.
        let (_, [a, b]) = from_sizes(&[solid(24, 90), solid(64, 10)]).unwrap();
        assert_eq!(
            (a.pixel(0, 0), b.pixel(0, 0)),
            (Some([0, 0, 0, 90]), Some([0, 0, 0, 10]))
        );
        // Only a small one: enlarged. A damaged one beside it is passed over.
        let mut damaged = solid(36, 1);
        damaged.rgba.clear();
        let (_, [a, b]) = from_sizes(&[damaged.clone(), solid(18, 40)]).unwrap();
        assert_eq!(
            (a.width, b.width, b.pixel(35, 35)),
            (18, 36, Some([0, 0, 0, 40]))
        );
        assert!(from_sizes(&[damaged.clone()]).is_none());
        // Sides too large for their bytes to be counted are damaged too, not a panic.
        (damaged.width, damaged.height) = (u32::MAX, u32::MAX);
        assert!(from_sizes(&[damaged]).is_none());
        assert!(from_sizes(&[]).is_none());
    }

    #[test]
    fn a_picture_with_nothing_or_too_little_in_it_makes_no_icon() {
        // A picture whose public fields were changed after it was made.
        let mut empty = Image::new(4, 4, vec![0; 64]).unwrap();
        empty.width = 0;
        assert!(pictures(&empty).is_none());
        let mut short = Image::new(4, 4, vec![0; 64]).unwrap();
        short.rgba.truncate(7);
        assert!(pictures(&short).is_none());
    }

    #[test]
    fn the_menus_rows_keep_ids_states_and_separators_without_access_marks() {
        let items = [
            Item::new(7, "&Play").hint("Space"),
            Item::new(8, "Shuffle").checked(true),
            Item::new(9, "Repeat").checked(false),
            Item {
                enabled: false,
                separator_before: true,
                ..Item::new(u32::MAX, "Tom && &Jerry")
            },
        ];
        let rows = rows(&super::super::entries(&items));
        let item = |tag, title: &str, tooltip: Option<&str>, enabled, on| Row::Item {
            tag,
            title: title.into(),
            tooltip: tooltip.map(Into::into),
            enabled,
            on,
        };
        assert_eq!(
            rows,
            [
                item(7, "Play", Some("Space"), true, false),
                item(8, "Shuffle", None, true, true),
                item(9, "Repeat", None, true, false),
                Row::Separator,
                item(u32::MAX, "Tom & Jerry", None, false, false),
            ]
        );
        assert!(super::rows(&[]).is_empty());
    }

    #[test]
    fn a_click_reports_and_a_secondary_or_control_click_opens_the_menu() {
        use Answer::{OpenMenu, Report};
        assert_eq!(answer(Press::Primary, false), Report(Event::Clicked));
        assert_eq!(answer(Press::Primary, true), OpenMenu);
        for control in [false, true] {
            assert_eq!(answer(Press::Secondary, control), OpenMenu);
            assert_eq!(answer(Press::Other, control), Report(Event::MiddleClicked));
            assert_eq!(answer(Press::NoPointer, control), Report(Event::Clicked));
        }
    }
}

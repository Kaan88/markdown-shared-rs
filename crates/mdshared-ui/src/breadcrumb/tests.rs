use super::*;
use crate::anim::{Clock, ManualClock};
use crate::gfx::{Gfx, Painter, Rect, Rgb};
use crate::glyph;
use crate::keys::{KeyName, Mods};
use crate::menu::Item;
use crate::press::LetGo;
use crate::theme::{DARK, LIGHT, Palette};
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT, Sizes};
use mdshared_text::Bitmap;
use std::time::Duration;

/// Deterministic fixed-width text measurement for headless model tests (8 px per char).
fn fixed_measure(_i: usize, label: &str, _is_last: bool) -> f32 {
    label.chars().count() as f32 * 8.0
}

fn plain() -> Mods {
    Mods::default()
}

fn sample_bar() -> PathBar<String, String> {
    PathBar::new()
        .with_segments([
            Segment::new("C:\\", "C:\\".to_string()),
            Segment::new("Users", "C:\\Users".to_string()),
            Segment::new("kaan", "C:\\Users\\kaan".to_string()),
            Segment::new("Documents", "C:\\Users\\kaan\\Documents".to_string()),
            Segment::new(
                "Projects",
                "C:\\Users\\kaan\\Documents\\Projects".to_string(),
            ),
            Segment::new(
                "mdfile",
                "C:\\Users\\kaan\\Documents\\Projects\\mdfile".to_string(),
            ),
        ])
        .with_edit_text("C:\\Users\\kaan\\Documents\\Projects\\mdfile")
}

// ---- defaults & optional controls ---------------------------------------------------------------

#[test]
fn up_and_star_are_off_by_default() {
    let bar = PathBar::<String>::new();
    assert!(!bar.has_up());
    assert!(!bar.has_star());
    assert!(!bar.is_starred());
    assert_eq!(bar.separator(), Separator::Chevron);
    assert_eq!(bar.overflow(), Overflow::CollapseMiddle);
    let layout = bar.layout_with(Rect::new(0.0, 0.0, 400.0, HEIGHT), fixed_measure);
    assert!(layout.up_rect().is_none());
    assert!(layout.star_rect().is_none());
}

// ---- layout across widths, collapse, scroll, and used/remaining space ---------------------------

#[test]
fn layout_shows_all_segments_when_wide_and_reports_used_and_remaining_space() {
    let bar = sample_bar();
    let area = Rect::new(10.0, 20.0, 900.0, HEIGHT);
    let layout = bar.layout_with(area, fixed_measure);

    assert_eq!(layout.visible_segments().len(), 6);
    assert!(layout.hidden_segments().is_empty());
    assert!(layout.overflow_rect().is_none());
    assert!((layout.natural_width() - bar.preferred_width_with(fixed_measure)).abs() < 0.01);

    // Every segment has a distinct non-overlapping hit rect and chevron rect.
    let mut prev_right = area.x;
    for (i, seg) in layout.visible_segments().iter().enumerate() {
        assert_eq!(seg.index, i);
        assert!(seg.rect.x >= prev_right);
        assert!(seg.rect.w >= MIN_SEGMENT_W);
        assert_eq!(layout.segment_rect(i), Some(seg.rect));
        assert_eq!(
            layout.segment_at(seg.rect.cx(), seg.rect.cy()),
            Some(i),
            "segment {i} hit-tests as a drop target"
        );
        let ch = seg.chevron_rect.expect("chevron after segment");
        assert_eq!(layout.chevron_rect(i), Some(ch));
        assert_eq!(layout.hit(ch.cx(), ch.cy()), Hit::Chevron(i));
        prev_right = ch.right();
    }

    // Used + remaining tile area exactly, leaving room for an adjacent caller control.
    assert!(layout.used_rect().w < area.w);
    assert!(layout.remaining_rect().w > 0.0);
    assert!((layout.used_rect().w + layout.remaining_rect().w - area.w).abs() < 0.01);
    assert!((layout.used_rect().right() - layout.remaining_rect().x).abs() < 0.01);
    assert!(layout.empty_rect().w > 0.0);
    assert_eq!(
        layout.hit(layout.empty_rect().cx(), layout.empty_rect().cy()),
        Hit::Empty
    );
}

#[test]
fn layout_collapses_middle_segments_into_overflow_when_narrow() {
    let bar = sample_bar();
    // Medium width: root + overflow + some trailing segments fit, middle hidden.
    let mid = bar.layout_with(Rect::new(0.0, 0.0, 290.0, HEIGHT), fixed_measure);
    assert!(mid.overflow_rect().is_some());
    assert!(!mid.hidden_segments().is_empty());
    assert_eq!(mid.visible_segments().first().unwrap().index, 0);
    assert_eq!(mid.visible_segments().last().unwrap().index, 5);
    // Hidden segments have no visible rect.
    for h in mid.hidden_segments() {
        assert!(mid.segment_rect(h).is_none());
    }
    let ov = mid.overflow_rect().unwrap();
    assert_eq!(mid.hit(ov.cx(), ov.cy()), Hit::Overflow);

    // Narrower width: even root + overflow + last won't fit -> root also collapses into overflow.
    let narrow = bar.layout_with(Rect::new(0.0, 0.0, 120.0, HEIGHT), fixed_measure);
    assert!(narrow.overflow_rect().is_some());
    assert_eq!(narrow.hidden_segments(), 0..5);
    assert_eq!(narrow.visible_segments().len(), 1);
    assert_eq!(narrow.visible_segments()[0].index, 5);

    // Very narrow width: single elided current segment, no panic.
    let tiny = bar.layout_with(Rect::new(0.0, 0.0, 60.0, HEIGHT), fixed_measure);
    assert_eq!(tiny.visible_segments().len(), 1);
    assert_eq!(tiny.visible_segments()[0].index, 5);
    assert!(tiny.visible_segments()[0].elided);
}

#[test]
fn scroll_overflow_keeps_all_segments_and_pans_with_wheel() {
    let mut bar = sample_bar()
        .with_overflow(Overflow::Scroll)
        .with_separator(Separator::Slash)
        .with_up(true)
        .with_star(true);
    let area = Rect::new(0.0, 0.0, 260.0, HEIGHT);

    // Starts scrolled to the trailing end so the current folder is visible.
    let l1 = bar.layout_with(area, fixed_measure);
    assert!(l1.overflow_rect().is_none());
    assert!(l1.hidden_segments().is_empty());
    assert!(l1.max_scroll() > 0.0);
    assert!(l1.can_scroll_left());
    assert!(!l1.can_scroll_right());
    assert!(l1.segment_rect(5).is_some());
    // Every visible hit rect stays strictly inside strip_rect.
    for seg in l1.visible_segments() {
        assert!(seg.rect.x >= l1.strip_rect().x - 0.01);
        assert!(seg.rect.right() <= l1.strip_rect().right() + 0.01);
    }

    // Wheel up/left scrolls toward the root.
    let o = bar.wheel(&l1, l1.strip_rect().cx(), l1.strip_rect().cy(), 0.0, 4.0);
    assert_eq!(o, Outcome::Redraw);
    let l2 = bar.layout_with(area, fixed_measure);
    assert!(l2.scroll() < l1.scroll());
    assert!(l2.can_scroll_right());
}

#[test]
fn nonsense_geometry_and_measurements_never_panic() {
    let mut bar = sample_bar().with_up(true).with_star(true);
    for bad in [
        Rect::default(),
        Rect::new(0.0, 0.0, -50.0, HEIGHT),
        Rect::new(f32::NAN, 0.0, 300.0, HEIGHT),
        Rect::new(0.0, 0.0, f32::INFINITY, HEIGHT),
        Rect::new(0.0, 0.0, 300.0, f32::NEG_INFINITY),
    ] {
        let l = bar.layout_with(bad, |_, _, _| f32::NAN);
        assert_eq!(l.hit(10.0, 10.0), Hit::Outside);
        assert_eq!(l.hit(f32::NAN, f32::INFINITY), Hit::Outside);
        assert_eq!(bar.press(&l, 10.0, 10.0), Outcome::Unused);
        assert_eq!(bar.press(&l, f32::NAN, 10.0), Outcome::Unused);
        assert_eq!(bar.wheel(&l, 10.0, 10.0, f32::NAN, 1.0), Outcome::Unused);
        assert!(l.damage_rect().is_none());
    }
    // Finite rect with NaN/inf/negative text widths still produces valid finite rects.
    let l = bar.layout_with(Rect::new(0.0, 0.0, 400.0, HEIGHT), |i, _, _| match i % 3 {
        0 => f32::NAN,
        1 => f32::INFINITY,
        _ => -20.0,
    });
    assert!(l.natural_width().is_finite());
    for seg in l.visible_segments() {
        assert!(seg.rect.x.is_finite() && seg.rect.w >= MIN_SEGMENT_W);
    }
}

// ---- pointer clicks, drag-off cancellation, Up & Star -------------------------------------------

#[test]
fn segment_up_and_star_clicks_fire_on_release_and_cancel_when_dragged_off() {
    let mut bar = sample_bar().with_up(true).with_star(true);
    let area = Rect::new(0.0, 0.0, 900.0, HEIGHT);
    let layout = bar.layout_with(area, fixed_measure);

    // Segment click (press + release on segment 1).
    let s1 = layout.segment_rect(1).unwrap();
    assert_eq!(bar.press(&layout, s1.cx(), s1.cy()), Outcome::Redraw);
    assert_eq!(
        bar.release(&layout, s1.cx(), s1.cy()),
        Outcome::Event(Event::SegmentActivated("C:\\Users".into()))
    );

    // Drag off cancels activation.
    assert_eq!(bar.press(&layout, s1.cx(), s1.cy()), Outcome::Redraw);
    assert_eq!(bar.release(&layout, 0.0, 500.0), Outcome::Redraw);

    // Up click.
    let up = layout.up_rect().unwrap();
    assert_eq!(bar.press(&layout, up.cx(), up.cy()), Outcome::Redraw);
    assert_eq!(
        bar.release(&layout, up.cx(), up.cy()),
        Outcome::Event(Event::UpPressed)
    );

    // Disabled Up ignores clicks.
    bar.set_up_enabled(false);
    assert_eq!(bar.press(&layout, up.cx(), up.cy()), Outcome::Taken);
    assert_eq!(bar.release(&layout, up.cx(), up.cy()), Outcome::Unused);

    // Star left-click toggles and emits StarToggled; right-click emits StarMenuRequested.
    let star = layout.star_rect().unwrap();
    assert!(!bar.is_starred());
    assert_eq!(bar.press(&layout, star.cx(), star.cy()), Outcome::Redraw);
    assert_eq!(
        bar.release(&layout, star.cx(), star.cy()),
        Outcome::Event(Event::StarToggled)
    );
    assert!(bar.is_starred());
    assert_eq!(
        bar.secondary_press(&layout, star.cx(), star.cy()),
        Outcome::Event(Event::StarMenuRequested)
    );

    // LetGo drops an armed press.
    assert_eq!(bar.press(&layout, s1.cx(), s1.cy()), Outcome::Redraw);
    assert!(bar.let_go());
    assert_eq!(bar.release(&layout, s1.cx(), s1.cy()), Outcome::Unused);
}

// ---- keyboard navigation & chevron opening ------------------------------------------------------

#[test]
fn keyboard_moves_between_segments_activates_and_opens_chevrons() {
    let mut bar = sample_bar().with_up(true).with_star(true);
    let layout = bar.layout_with(Rect::new(0.0, 0.0, 900.0, HEIGHT), fixed_measure);

    // Right starts on Up, then Segment(0), Segment(1)...
    assert_eq!(
        bar.key(&layout, &KeyName::Right, plain(), None, false),
        Outcome::Redraw
    );
    assert_eq!(bar.focused_item(), Some(FocusTarget::Up));
    assert_eq!(
        bar.key(&layout, &KeyName::Enter, plain(), None, false),
        Outcome::Event(Event::UpPressed)
    );

    assert_eq!(
        bar.key(&layout, &KeyName::Right, plain(), None, false),
        Outcome::Redraw
    );
    assert_eq!(bar.focused_item(), Some(FocusTarget::Segment(0)));
    assert_eq!(
        bar.key(&layout, &KeyName::Space, plain(), None, false),
        Outcome::Event(Event::SegmentActivated("C:\\".into()))
    );

    // Down opens the chevron menu in pending state.
    assert_eq!(
        bar.key(&layout, &KeyName::Down, plain(), None, false),
        Outcome::Event(Event::ChevronOpened("C:\\".into()))
    );
    assert!(bar.is_menu_pending());
    assert_eq!(bar.open_chevron_key(), Some(&"C:\\".to_string()));

    // Escape closes the pending menu and keeps focus on Segment(0).
    assert_eq!(
        bar.key(&layout, &KeyName::Escape, plain(), None, false),
        Outcome::Redraw
    );
    assert!(!bar.is_popup_open());
    assert_eq!(bar.focused_item(), Some(FocusTarget::Segment(0)));

    // Alt+Down also opens the chevron menu.
    let alt = Mods {
        alt: true,
        ..Default::default()
    };
    assert_eq!(
        bar.key(&layout, &KeyName::Down, alt, None, false),
        Outcome::Event(Event::ChevronOpened("C:\\".into()))
    );
    bar.close_popup();

    // End jumps to Star; Shift+F10 requests the Star menu.
    assert_eq!(
        bar.key(&layout, &KeyName::End, plain(), None, false),
        Outcome::Redraw
    );
    assert_eq!(bar.focused_item(), Some(FocusTarget::Star));
    let shift = Mods {
        shift: true,
        ..Default::default()
    };
    assert_eq!(
        bar.key(&layout, &KeyName::F(10), shift, None, false),
        Outcome::Event(Event::StarMenuRequested)
    );
}

// ---- async chevron menu & overflow menu ---------------------------------------------------------

#[test]
fn async_chevron_menu_shows_pending_ignores_stale_and_chooses_item_once_filled() {
    let mut bar = sample_bar();
    let layout = bar.layout_with(Rect::new(0.0, 0.0, 900.0, HEIGHT), fixed_measure);

    // Click segment 1's chevron.
    let ch1 = layout.chevron_rect(1).unwrap();
    assert_eq!(
        bar.press(&layout, ch1.cx(), ch1.cy()),
        Outcome::Event(Event::ChevronOpened("C:\\Users".into()))
    );
    assert!(bar.is_menu_pending());

    // Enter while pending does nothing and keeps menu open.
    assert_eq!(
        bar.key(&layout, &KeyName::Enter, plain(), None, false),
        Outcome::Taken
    );
    assert!(bar.is_menu_pending());

    // Stale response for another segment is ignored.
    assert!(!bar.set_menu_items(
        &"C:\\".to_string(),
        vec![Item::new("Windows".into(), "Windows")]
    ));
    assert!(bar.is_menu_pending());

    // Matching async fill populates the open menu.
    assert!(bar.set_menu_items(
        &"C:\\Users".to_string(),
        vec![
            Item::new("C:\\Users\\Public".into(), "Public").icon(glyph::FOLDER),
            Item::new("C:\\Users\\kaan".into(), "kaan")
                .icon(glyph::FOLDER)
                .checked(true),
        ]
    ));
    assert!(!bar.is_menu_pending());

    // Down twice -> highlights "kaan", Enter chooses it.
    assert_eq!(
        bar.key(&layout, &KeyName::Down, plain(), None, false),
        Outcome::Redraw
    );
    assert_eq!(
        bar.key(&layout, &KeyName::Down, plain(), None, false),
        Outcome::Redraw
    );
    assert_eq!(
        bar.key(&layout, &KeyName::Enter, plain(), None, false),
        Outcome::Event(Event::MenuItemChosen(
            "C:\\Users".into(),
            "C:\\Users\\kaan".into()
        ))
    );
    assert!(!bar.is_popup_open());
}

#[test]
fn overflow_menu_lists_hidden_segments_and_activates_chosen_segment() {
    let mut bar = sample_bar();
    let layout = bar.layout_with(Rect::new(0.0, 0.0, 290.0, HEIGHT), fixed_measure);
    let hidden = layout.hidden_segments();
    assert!(!hidden.is_empty());
    let first_hidden_key = bar.segments()[hidden.start].key.clone();

    let ov = layout.overflow_rect().unwrap();
    assert_eq!(
        bar.press(&layout, ov.cx(), ov.cy()),
        Outcome::Event(Event::OverflowOpened)
    );
    assert!(bar.is_overflow_open());

    // Down highlights first hidden segment, Enter activates it.
    assert_eq!(
        bar.key(&layout, &KeyName::Down, plain(), None, false),
        Outcome::Redraw
    );
    assert_eq!(
        bar.key(&layout, &KeyName::Enter, plain(), None, false),
        Outcome::Event(Event::SegmentActivated(first_hidden_key))
    );
    assert!(!bar.is_overflow_open());
}

// ---- edit mode, async completions, extra row, and error message ---------------------------------

#[test]
fn edit_mode_transitions_selection_submit_error_and_cancel() {
    let mut bar = sample_bar();
    let layout = bar.layout_with(Rect::new(0.0, 0.0, 900.0, HEIGHT), fixed_measure);

    // Click empty area enters edit mode with the whole path selected.
    let empty = layout.empty_rect();
    assert_eq!(
        bar.press(&layout, empty.cx(), empty.cy()),
        Outcome::Event(Event::EditBegan)
    );
    assert!(bar.is_editing());
    assert_eq!(bar.text(), "C:\\Users\\kaan\\Documents\\Projects\\mdfile");
    assert_eq!(bar.field().caret(), (bar.text().len(), 0));

    // Escape restores breadcrumbs.
    let edit_layout = bar.layout_with(Rect::new(0.0, 0.0, 900.0, HEIGHT), fixed_measure);
    assert_eq!(
        bar.key(&edit_layout, &KeyName::Escape, plain(), None, false),
        Outcome::Event(Event::Cancelled)
    );
    assert!(!bar.is_editing());

    // begin_edit (e.g. Ctrl+L / Alt+D / F4) enters edit mode again.
    assert_eq!(bar.begin_edit(), Outcome::Event(Event::EditBegan));
    assert!(bar.is_editing());

    // Typing replaces the selection and emits TextChanged immediately.
    let edit_layout = bar.layout_with(Rect::new(0.0, 0.0, 900.0, HEIGHT), fixed_measure);
    assert_eq!(
        bar.key(
            &edit_layout,
            &KeyName::Char('C'),
            plain(),
            Some("C:\\nope"),
            false
        ),
        Outcome::Event(Event::TextChanged("C:\\nope".into()))
    );

    // Enter submits without forcing exit so the app can report an error message.
    assert_eq!(
        bar.key(&edit_layout, &KeyName::Enter, plain(), None, false),
        Outcome::Event(Event::Submitted("C:\\nope".into()))
    );
    assert!(bar.is_editing());
    bar.set_error("No such folder");
    assert_eq!(bar.message(), Some(("No such folder", MessageTone::Error)));
    let err_layout = bar.layout_with(Rect::new(0.0, 0.0, 900.0, HEIGHT), fixed_measure);
    assert!(err_layout.message_rect().is_some());

    // Typing clears the error message automatically.
    assert_eq!(
        bar.key(&err_layout, &KeyName::Backspace, plain(), None, false),
        Outcome::Event(Event::TextChanged("C:\\nop".into()))
    );
    assert!(bar.message().is_none());

    // Click outside restores breadcrumbs.
    assert_eq!(
        bar.press(&err_layout, 10.0, 200.0),
        Outcome::Event(Event::Cancelled)
    );
    assert!(!bar.is_editing());
}

#[test]
fn async_completions_tab_accept_down_walk_and_extra_row_never_block_typing() {
    let mut bar = sample_bar();
    bar.begin_edit();
    let layout = bar.layout_with(Rect::new(0.0, 0.0, 600.0, HEIGHT), fixed_measure);

    // Type "C:\\Pr" while completions are not yet available.
    assert_eq!(
        bar.key(&layout, &KeyName::Char('C'), plain(), Some("C:\\Pr"), false),
        Outcome::Event(Event::TextChanged("C:\\Pr".into()))
    );

    // App provides an explicit extra row immediately.
    bar.set_extra_row(Some(
        ExtraRow::new("Search for 'C:\\Pr'")
            .with_icon(glyph::SEARCH)
            .with_value("C:\\Pr"),
    ));
    assert!(bar.is_completion_open());

    // Stale async completion for an older text is ignored.
    assert!(!bar.set_completions("C:\\P", vec![Completion::new("C:\\ProgramData")]));

    // Matching async completions arrive.
    assert!(bar.set_completions(
        "C:\\Pr",
        vec![
            Completion::new("Projects")
                .with_value("C:\\Projects\\")
                .with_icon(glyph::FOLDER),
            Completion::new("Program Files")
                .with_value("C:\\Program Files\\")
                .with_icon(glyph::FOLDER),
        ]
    ));

    // Down moves through completions and onto the extra row.
    assert_eq!(
        bar.key(&layout, &KeyName::Down, plain(), None, false),
        Outcome::Redraw
    ); // row 0: Projects
    assert_eq!(
        bar.key(&layout, &KeyName::Down, plain(), None, false),
        Outcome::Redraw
    ); // row 1: Program Files
    assert_eq!(
        bar.key(&layout, &KeyName::Down, plain(), None, false),
        Outcome::Redraw
    ); // row 2: Search for 'C:\Pr'

    // Enter on the extra row emits ExtraRowActivated.
    assert_eq!(
        bar.key(&layout, &KeyName::Enter, plain(), None, false),
        Outcome::Event(Event::ExtraRowActivated("C:\\Pr".into()))
    );

    // Re-populate and test Tab acceptance (puts value into field and emits TextChanged).
    assert!(bar.set_completions(
        "C:\\Pr",
        vec![
            Completion::new("Projects").with_value("C:\\Projects\\"),
            Completion::new("Program Files").with_value("C:\\Program Files\\"),
        ]
    ));
    assert_eq!(
        bar.key(&layout, &KeyName::Tab, plain(), None, false),
        Outcome::Event(Event::TextChanged("C:\\Projects\\".into()))
    );
    assert!(bar.is_editing());
    assert_eq!(bar.text(), "C:\\Projects\\");

    // Typing continues unblocked right after Tab.
    assert_eq!(
        bar.key(&layout, &KeyName::Char('a'), plain(), Some("a"), false),
        Outcome::Event(Event::TextChanged("C:\\Projects\\a".into()))
    );
}

// ---- generic non-filesystem segments (Inbound: SFTP / WebDAV / S3) ------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
struct RemoteKey {
    scheme: &'static str,
    host: String,
    path: String,
}

#[test]
fn generic_non_filesystem_remote_segments_work_without_local_path_assumptions() {
    let mut bar: PathBar<RemoteKey, String> = PathBar::new()
        .with_separator(Separator::Slash)
        .with_overflow(Overflow::Scroll)
        .with_up(true)
        .with_star(true)
        .with_segments([
            Segment::new(
                "s3://prod-assets",
                RemoteKey {
                    scheme: "s3",
                    host: "prod-assets".into(),
                    path: "".into(),
                },
            )
            .with_icon(glyph::GLOBE),
            Segment::new(
                "uploads",
                RemoteKey {
                    scheme: "s3",
                    host: "prod-assets".into(),
                    path: "uploads".into(),
                },
            ),
            Segment::new(
                "2026-12",
                RemoteKey {
                    scheme: "s3",
                    host: "prod-assets".into(),
                    path: "uploads/2026-12".into(),
                },
            ),
        ])
        .with_edit_text("s3://prod-assets/uploads/2026-12");

    let layout = bar.layout_with(Rect::new(0.0, 0.0, 480.0, HEIGHT), fixed_measure);
    // Passive Slash separators create no chevron buttons.
    for seg in layout.visible_segments() {
        assert!(seg.chevron_rect.is_none());
    }
    let s1 = layout.segment_rect(1).unwrap();
    bar.press(&layout, s1.cx(), s1.cy());
    assert_eq!(
        bar.release(&layout, s1.cx(), s1.cy()),
        Outcome::Event(Event::SegmentActivated(RemoteKey {
            scheme: "s3",
            host: "prod-assets".into(),
            path: "uploads".into(),
        }))
    );

    // Inline edit preserves remote URI verbatim.
    assert_eq!(bar.begin_edit(), Outcome::Event(Event::EditBegan));
    assert_eq!(bar.text(), "s3://prod-assets/uploads/2026-12");
}

#[test]
fn local_path_helpers_split_paths_and_strip_verbatim_prefixes() {
    #[cfg(windows)]
    {
        let segs = segments_from_path(Path::new(r"\\?\C:\Users\kaan\Projects"));
        assert_eq!(segs.len(), 4);
        assert_eq!(segs[0].label, r"C:\");
        assert_eq!(segs[0].key, PathBuf::from(r"C:\"));
        assert_eq!(segs[3].label, "Projects");
        assert_eq!(segs[3].key, PathBuf::from(r"C:\Users\kaan\Projects"));
    }
    #[cfg(not(windows))]
    {
        let segs = segments_from_path(Path::new("/usr/local/bin"));
        assert_eq!(segs.len(), 4);
        assert_eq!(segs[0].label, "/");
        assert_eq!(segs[0].key, PathBuf::from("/"));
        assert_eq!(segs[3].label, "bin");
        assert_eq!(segs[3].key, PathBuf::from("/usr/local/bin"));
    }

    let verbatim = edit_text_from_path(Path::new(r"\\?\C:\Users\kaan"));
    assert_eq!(verbatim, r"C:\Users\kaan");
}

#[test]
fn set_menu_failed_and_empty_items_show_disabled_placeholder_without_panicking() {
    let mut bar = sample_bar();
    let layout = bar.layout_with(Rect::new(0.0, 0.0, 900.0, HEIGHT), fixed_measure);
    let ch0 = layout.chevron_rect(0).unwrap();
    assert_eq!(
        bar.press(&layout, ch0.cx(), ch0.cy()),
        Outcome::Event(Event::ChevronOpened("C:\\".into()))
    );
    assert!(bar.set_menu_items(&"C:\\".to_string(), Vec::new()));
    assert!(!bar.is_menu_pending());
    assert_eq!(
        bar.key(&layout, &KeyName::Enter, plain(), None, false),
        Outcome::Taken
    );
    assert!(bar.set_menu_failed(&"C:\\".to_string(), "Access denied"));
    assert_eq!(
        bar.key(&layout, &KeyName::Enter, plain(), None, false),
        Outcome::Taken
    );
    assert_eq!(
        bar.key(&layout, &KeyName::Escape, plain(), None, false),
        Outcome::Redraw
    );
    assert!(!bar.is_popup_open());
}

#[test]
fn placed_chevron_and_completion_menus_respond_to_pointer_click_and_release() {
    let mut gfx = Gfx::new();
    let mut bmp = Bitmap::new(600, 300);
    let win = Rect::new(0.0, 0.0, 600.0, 300.0);
    let bar_r = Rect::new(10.0, 10.0, 580.0, HEIGHT);

    let mut bar = sample_bar();
    let layout;
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        layout = bar.layout(&mut p, bar_r);
        let ch0 = layout.chevron_rect(0).unwrap();
        bar.press(&layout, ch0.cx(), ch0.cy());
        bar.set_menu_items(
            &"C:\\".to_string(),
            vec![
                Item::new("C:\\Users".into(), "Users"),
                Item::new("C:\\Windows".into(), "Windows"),
            ],
        );
        draw_pathbar_popup(&mut p, &LIGHT, &layout, &mut bar, win);
    }
    // Click second row of placed chevron menu.
    let row1 = match &bar.popup {
        Some(OpenPopup::Chevron { menu, .. }) => menu.row_rect(1),
        _ => panic!("expected chevron popup"),
    };
    assert_eq!(bar.press(&layout, row1.cx(), row1.cy()), Outcome::Redraw);
    assert_eq!(
        bar.release(&layout, row1.cx(), row1.cy()),
        Outcome::Event(Event::MenuItemChosen("C:\\".into(), "C:\\Windows".into()))
    );
}

#[test]
fn shaped_edit_routes_and_ime_commit_work_with_manual_clock() {
    let clock = ManualClock::new();
    let mut gfx = Gfx::new();
    let mut bar = sample_bar();
    bar.begin_edit_with("abc");
    let edit_layout = bar.layout_with(Rect::new(0.0, 0.0, 500.0, HEIGHT), fixed_measure);

    // Click inside text field via edit_press / edit_release.
    let f = edit_layout.text_rect();
    let o = bar.edit_press(
        &edit_layout,
        &mut gfx,
        1.0,
        (f.x + 2.0, f.cy()),
        plain(),
        clock.now(),
    );
    assert!(o.taken());
    let _ = bar.edit_release(
        &edit_layout,
        &mut gfx,
        1.0,
        (f.x + 2.0, f.cy()),
        clock.now(),
    );

    // IME preedit + commit.
    assert_eq!(
        bar.preedit(Preedit::new("x".into(), Some((0, 1)))),
        Outcome::Redraw
    );
    assert_eq!(
        bar.commit_text("Z"),
        Outcome::Event(Event::TextChanged(bar.text().to_string()))
    );

    // set_segments restores breadcrumbs and clears editing state.
    bar.set_segments([Segment::new("root", "root".to_string())]);
    assert!(!bar.is_editing());
}

#[test]
fn preferred_width_matches_independent_sum_calculation() {
    let bar = sample_bar().with_up(true).with_star(true);
    let got = bar.preferred_width_with(fixed_measure);
    let expected: f32 = (UP_W + BUTTON_GAP)
        + BAR_PAD
        + bar
            .segments()
            .iter()
            .map(|s| {
                let sw = (s.label.chars().count() as f32 * 8.0 + 2.0 * SEGMENT_PAD)
                    .ceil()
                    .max(MIN_SEGMENT_W);
                sw + CHEVRON_W
            })
            .sum::<f32>()
        + (2.0 + STAR_W);
    assert!(
        (got - expected).abs() < 0.01,
        "got {got}, expected {expected}"
    );
}

// ---- accessibility ------------------------------------------------------------------------------

#[cfg(feature = "a11y")]
#[test]
fn a11y_exposes_segments_chevrons_optional_buttons_edit_field_and_popups() {
    use crate::a11y::{self, Tree};
    use accesskit::{HasPopup, Role, Toggled};

    let mut bar = sample_bar()
        .with_up(true)
        .with_star(true)
        .with_starred(true);
    let layout = bar.layout_with(Rect::new(0.0, 0.0, 900.0, HEIGHT), fixed_measure);
    let root = a11y::id("Window");
    let mut tree = Tree::new(root);

    // 1. Breadcrumb mode.
    tree.begin();
    let nodes = bar.a11y(&mut tree, &layout, "Address bar", "PathBar");
    let mut kids = vec![nodes.bar];
    if let Some(p) = nodes.popup {
        kids.push(p.popup);
    }
    tree.add(root, a11y::window("Test", 1.0, kids));
    let update = tree.end(nodes.focus);

    let find = |author: &str| {
        let nid = a11y::id(author);
        update
            .nodes
            .iter()
            .find(|(id, _)| *id == nid)
            .map(|(_, n)| n)
    };
    assert_eq!(find("PathBar").unwrap().role(), Role::Group);
    assert_eq!(find("PathBarUp").unwrap().role(), Role::Button);
    assert_eq!(find("PathBarSegment0").unwrap().role(), Role::Button);
    assert_eq!(find("PathBarSegment0").unwrap().label(), Some("C:\\"));
    let ch0 = find("PathBarChevron0").unwrap();
    assert_eq!(ch0.role(), Role::Button);
    assert_eq!(ch0.has_popup(), Some(HasPopup::Menu));
    assert_eq!(ch0.is_expanded(), Some(false));
    let star = find("PathBarStar").unwrap();
    assert_eq!(star.toggled(), Some(Toggled::True));

    // Target reverse lookup.
    assert_eq!(
        bar.a11y_target(&layout, "PathBar", a11y::id("PathBarUp")),
        Some(A11yTarget::Up)
    );
    assert_eq!(
        bar.a11y_target(&layout, "PathBar", a11y::id("PathBarSegment2")),
        Some(A11yTarget::Segment(2))
    );
    assert_eq!(
        bar.a11y_target(&layout, "PathBar", a11y::id("PathBarChevron2")),
        Some(A11yTarget::Chevron(2))
    );
    assert_eq!(
        bar.a11y_target(&layout, "PathBar", a11y::id("PathBarStar")),
        Some(A11yTarget::Star)
    );

    // 2. Edit mode with completion popup and message line.
    bar.begin_edit();
    bar.set_error("No such folder");
    bar.replace_completions(vec![Completion::new("C:\\Users")]);
    let edit_layout = bar.layout_with(Rect::new(0.0, 0.0, 900.0, HEIGHT), fixed_measure);

    tree.begin();
    let enodes = bar.a11y(&mut tree, &edit_layout, "Address bar", "PathBar");
    assert!(enodes.popup.is_some());
    let mut ekids = vec![enodes.bar];
    if let Some(p) = enodes.popup {
        ekids.push(p.popup);
    }
    tree.add(root, a11y::window("Test", 1.0, ekids));
    let eupdate = tree.end(enodes.focus);

    let find_e = |author: &str| {
        let nid = a11y::id(author);
        eupdate
            .nodes
            .iter()
            .find(|(id, _)| *id == nid)
            .map(|(_, n)| n)
    };
    let field_node = find_e("PathBarField").unwrap();
    assert_eq!(field_node.role(), Role::EditableComboBox);
    assert_eq!(field_node.is_expanded(), Some(true));
    assert_eq!(
        find_e("PathBarMessage").unwrap().value(),
        Some("No such folder")
    );
    assert_eq!(
        bar.a11y_target(&edit_layout, "PathBar", a11y::id("PathBarField")),
        Some(A11yTarget::Field)
    );
}

// ---- drawing smoke tests ------------------------------------------------------------------------

fn count_non_ground(bmp: &Bitmap, ground: Rgb) -> usize {
    let bg = [ground[2], ground[1], ground[0]];
    bmp.pixels.chunks(4).filter(|px| px[..3] != bg).count()
}

#[test]
fn draw_smoke_renders_breadcrumbs_edit_mode_and_popups_across_palettes() {
    let palettes: [Palette; 4] = [LIGHT, DARK, HIGH_CONTRAST_LIGHT, HIGH_CONTRAST_DARK];
    let mut gfx = Gfx::new();

    for (pi, pal) in palettes.iter().enumerate() {
        for scale in [1.0f32, 1.5] {
            let (w, h) = (520.0, 220.0);
            let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
            let mut bar = sample_bar()
                .with_up(true)
                .with_star(true)
                .with_starred(true);
            {
                let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                p.fill(Rect::new(0.0, 0.0, w, h), pal.page);

                // Breadcrumb mode with open chevron menu and drop target.
                let bar_r = Rect::new(12.0, 12.0, 496.0, HEIGHT);
                let layout = bar.layout(&mut p, bar_r);
                let ch0 = layout.chevron_rect(0).unwrap();
                bar.press(&layout, ch0.cx(), ch0.cy());
                bar.set_menu_items(
                    &"C:\\".to_string(),
                    vec![
                        Item::new("Users".into(), "Users").icon(glyph::FOLDER),
                        Item::new("Windows".into(), "Windows").icon(glyph::FOLDER),
                    ],
                );
                let look = DrawLook {
                    focused: true,
                    ring_visible: true,
                    high_contrast: pi >= 2,
                    drop_target: Some(2),
                    sizes: Sizes::DEFAULT,
                    ..Default::default()
                };
                draw_pathbar(&mut p, pal, &layout, &mut bar, look, true);
                draw_pathbar_popup(&mut p, pal, &layout, &mut bar, Rect::new(0.0, 0.0, w, h));
            }
            assert!(
                count_non_ground(&bmp, pal.page) > 400,
                "palette {pi} scale {scale}: breadcrumb mode drew pixels"
            );

            // Edit mode with blinking caret, error message and completion popup.
            let mut bmp2 = Bitmap::new((w * scale) as u32, (h * scale) as u32);
            let clock = ManualClock::new();
            let mut anim = crate::anim::Animator::new();
            anim.begin_frame(clock.now());
            bar.begin_edit();
            bar.set_error("No such folder");
            bar.replace_completions(vec![
                Completion::new("Projects")
                    .with_value("C:\\Projects\\")
                    .with_icon(glyph::FOLDER),
            ]);
            bar.set_extra_row(Some(
                ExtraRow::new("Search for 'mdfile'").with_icon(glyph::SEARCH),
            ));
            {
                let mut p = Painter::new(&mut bmp2, &mut gfx, scale);
                p.fill(Rect::new(0.0, 0.0, w, h), pal.page);
                let bar_r = Rect::new(12.0, 12.0, 496.0, HEIGHT);
                let layout = bar.layout(&mut p, bar_r);
                let look = DrawLook {
                    focused: true,
                    high_contrast: pi >= 2,
                    ..Default::default()
                };
                draw_pathbar_blinking(
                    &mut p,
                    pal,
                    &mut anim,
                    "pathbar",
                    Some(Duration::from_millis(530)),
                    &layout,
                    &mut bar,
                    look,
                );
                draw_pathbar_popup(&mut p, pal, &layout, &mut bar, Rect::new(0.0, 0.0, w, h));
            }
            let _ = anim.end_frame();
            assert!(
                count_non_ground(&bmp2, pal.page) > 400,
                "palette {pi} scale {scale}: edit mode drew pixels"
            );
        }
    }
}

/// Visual specimen sheet for human inspection (not seen by a person yet):
/// `cargo test -p mdshared-ui breadcrumb_sheet -- --ignored`, then open
/// `target/specimen/breadcrumb.png` and `target/specimen/breadcrumb-150.png`.
#[test]
#[ignore]
fn breadcrumb_sheet() {
    let (w, h) = (760.0, 620.0);
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).unwrap();

    for (scale, file) in [(1.0f32, "breadcrumb.png"), (1.5, "breadcrumb-150.png")] {
        let mut bmp = Bitmap::new((w * scale) as u32, (h * scale) as u32);
        let mut gfx = Gfx::new();
        {
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            for (half, pal) in [&LIGHT, &DARK].into_iter().enumerate() {
                let oy = half as f32 * (h / 2.0);
                let win = Rect::new(0.0, oy, w, h / 2.0);
                p.fill(win, pal.page);

                // Row 1: mdfile full chevron breadcrumbs with drop-target highlight.
                let mut mdfile = sample_bar();
                let r1 = Rect::new(16.0, oy + 16.0, 728.0, HEIGHT);
                let l1 = mdfile.layout(&mut p, r1);
                draw_pathbar(
                    &mut p,
                    pal,
                    &l1,
                    &mut mdfile,
                    DrawLook {
                        drop_target: Some(3),
                        ..Default::default()
                    },
                    false,
                );

                // Row 2: mdfile collapsed middle ("…") + Inbound Up/Scroll/Star beside a filter box.
                let mut collapsed = sample_bar();
                let r2a = Rect::new(16.0, oy + 62.0, 290.0, HEIGHT);
                let l2a = collapsed.layout(&mut p, r2a);
                draw_pathbar(
                    &mut p,
                    pal,
                    &l2a,
                    &mut collapsed,
                    DrawLook::default(),
                    false,
                );

                let mut inbound: PathBar<String> = PathBar::new()
                    .with_separator(Separator::Slash)
                    .with_overflow(Overflow::Scroll)
                    .with_up(true)
                    .with_star(true)
                    .with_starred(true)
                    .with_segments([
                        Segment::new("sftp://prod", "/".into()).with_icon(glyph::GLOBE),
                        Segment::new("var", "/var".into()),
                        Segment::new("log", "/var/log".into()),
                        Segment::new("nginx", "/var/log/nginx".into()),
                    ]);
                let r2b = Rect::new(322.0, oy + 62.0, 290.0, HEIGHT);
                let l2b = inbound.layout(&mut p, r2b);
                draw_pathbar(&mut p, pal, &l2b, &mut inbound, DrawLook::default(), false);
                // Caller-placed inline filter box beside the Inbound path bar.
                let filter_r = Rect::new(r2b.right() + 8.0, oy + 62.0, 124.0, HEIGHT);
                p.frame(filter_r, RADIUS, pal.field, pal.line);
                p.text(
                    Face::Ui,
                    TEXT,
                    filter_r.x + 10.0,
                    filter_r.cy(),
                    "Filter…",
                    pal.muted,
                    filter_r.w - 20.0,
                );

                // Row 3: Edit mode with error message + completion dropdown + extra row.
                let mut editing = sample_bar();
                editing.begin_edit_with("C:\\Users\\kaan\\Pr");
                editing.set_error("No such folder");
                editing.replace_completions(vec![
                    Completion::new("Projects")
                        .with_value("C:\\Users\\kaan\\Projects\\")
                        .with_icon(glyph::FOLDER),
                    Completion::new("Presentations")
                        .with_value("C:\\Users\\kaan\\Presentations\\")
                        .with_icon(glyph::FOLDER),
                ]);
                editing.set_extra_row(Some(
                    ExtraRow::new("Search for 'Pr'").with_icon(glyph::SEARCH),
                ));
                let r3 = Rect::new(16.0, oy + 112.0, 360.0, HEIGHT);
                let l3 = editing.layout(&mut p, r3);
                draw_pathbar(
                    &mut p,
                    pal,
                    &l3,
                    &mut editing,
                    DrawLook {
                        focused: true,
                        ..Default::default()
                    },
                    true,
                );
                draw_pathbar_popup(&mut p, pal, &l3, &mut editing, win);

                // Row 3 right: Open chevron menu.
                let mut chev = sample_bar();
                let r3b = Rect::new(400.0, oy + 112.0, 344.0, HEIGHT);
                let l3b = chev.layout(&mut p, r3b);
                let ch0 = l3b.chevron_rect(0).unwrap();
                chev.press(&l3b, ch0.cx(), ch0.cy());
                chev.set_menu_items(
                    &"C:\\".to_string(),
                    vec![
                        Item::new("Users".into(), "Users")
                            .icon(glyph::FOLDER)
                            .checked(true),
                        Item::new("Program Files".into(), "Program Files").icon(glyph::FOLDER),
                        Item::new("Windows".into(), "Windows").icon(glyph::FOLDER),
                    ],
                );
                draw_pathbar(&mut p, pal, &l3b, &mut chev, DrawLook::default(), false);
                draw_pathbar_popup(&mut p, pal, &l3b, &mut chev, win);
            }
        }
        bmp.write_png(&out.join(file)).unwrap();
    }
}

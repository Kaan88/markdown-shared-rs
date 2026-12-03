//! Two plain Win32 child controls in toolkit layout slots. The first moves between slots,
//! then both are captured for a scrim, then live again. The program closes itself.
//! `--shot PATH` saves the actual toolkit frame with the native captures under the scrim.

#[cfg(windows)]
#[path = "child_windows/platform.rs"]
mod platform;

#[cfg(not(windows))]
fn main() {
    eprintln!("Native child windows are not supported on this system.");
}

#[cfg(windows)]
fn main() {
    use std::cell::{Cell, RefCell};
    use std::path::PathBuf;
    use std::rc::{Rc, Weak};
    use std::time::Duration;

    use mdshared_text::image::Image;
    use mdshared_ui::child_window::{
        CaptureSource, DeviceBounds, Error, Id, SetBounds, Visibility,
    };
    use mdshared_ui::gfx::{Face, Painter, Rect, rgb};
    use mdshared_ui::host::{self, App, Config, Cx, Event};
    use mdshared_ui::layout::{Flex, Insets, Item};
    use mdshared_ui::overlay;
    use mdshared_ui::theme::LIGHT;

    struct BoundsProbe {
        control: Weak<platform::Control>,
        bounds: RefCell<Vec<DeviceBounds>>,
        shown: RefCell<Vec<bool>>,
        /// At each hide, the parent's own pixel a quarter into the slot being left (clear of
        /// the button's caption): by then the host must have written that frame's picture
        /// there, under the child.
        under: RefCell<Vec<Option<u32>>>,
        fail: Cell<bool>,
    }

    impl SetBounds for BoundsProbe {
        fn set_device_bounds(&self, bounds: DeviceBounds) -> bool {
            self.bounds.borrow_mut().push(bounds);
            !self.fail.get()
                && self
                    .control
                    .upgrade()
                    .is_some_and(|c| c.set_device_bounds(bounds))
        }

        fn set_visible(&self, shown: bool) {
            self.shown.borrow_mut().push(shown);
            if !shown {
                let b = self.bounds.borrow().last().copied();
                let under = b
                    .zip(self.control.upgrade())
                    .and_then(|(b, c)| c.parent_pixel(b.x + b.width / 4, b.y + b.height / 4));
                self.under.borrow_mut().push(under);
            }
        }
    }

    #[derive(Default)]
    struct Demo {
        children: Option<[(Id, Rc<platform::Control>); 2]>,
        probe: Option<Rc<BoundsProbe>>,
        captures: Option<[Image; 2]>,
        stage: u8,
        shot: Option<PathBuf>,
        /// The scrim frame's own pixel a quarter into B's slot, as `0x00BBGGRR`.
        scrim_under_b: Option<u32>,
    }

    fn slots(size: (f32, f32), moved: bool) -> [Rect; 3] {
        let row = Rect::new(0.0, 108.0, size.0, (size.1 - 192.0).max(0.0));
        let boxes = Flex::row()
            .padding(Insets::xy(24.0, 0.0))
            .gap(12.0)
            .layout(row, &[Item::flex(1.0); 3]);
        [
            boxes[if moved { 2 } else { 0 }],
            boxes[1],
            boxes[if moved { 0 } else { 2 }],
        ]
    }

    fn physical(r: Rect, scale: f32) -> DeviceBounds {
        let edge = |v: f32| (v * scale).round() as i32;
        let (x, y) = (edge(r.x), edge(r.y));
        DeviceBounds {
            x,
            y,
            width: edge(r.right()) - x,
            height: edge(r.bottom()) - y,
        }
    }

    fn check_bounds(cx: &Cx<'_, ()>, controls: &[(Id, Rc<platform::Control>); 2], moved: bool) {
        let rects = slots(cx.size(), moved);
        let scale = cx.scale();
        for ((_, control), r) in controls.iter().zip(rects) {
            let DeviceBounds {
                x,
                y,
                width,
                height,
            } = physical(r, scale);
            assert_eq!(control.bounds(), (x, y, x + width, y + height));
        }
    }

    impl App for Demo {
        type Message = ();

        fn start(&mut self, cx: &mut Cx<'_, ()>) {
            let a = Rc::new(platform::Control::edit(
                cx.window(),
                "A  |  Editable native child",
            ));
            let b = Rc::new(platform::Control::button(
                cx.window(),
                "B  |  Native button",
            ));
            let probe = Rc::new(BoundsProbe {
                control: Rc::downgrade(&b),
                bounds: RefCell::default(),
                shown: RefCell::default(),
                under: RefCell::default(),
                fail: Cell::default(),
            });
            assert_eq!(
                cx.register_child(platform::raw(cx.window())),
                Err(Error::InvalidWindow)
            );
            let id_a = cx
                .register_child(a.raw())
                .expect("register the edit control");
            let id_b = cx
                .register_child_with_bounds(b.raw(), probe.clone())
                .expect("register the button with an adapter");
            assert_eq!(cx.register_child(a.raw()), Err(Error::AlreadyRegistered));
            assert_eq!(
                cx.place_child(id_a, Rect::default(), Visibility::Hidden),
                Err(Error::NotDrawing)
            );
            assert_eq!(
                cx.capture_child(id_a, CaptureSource::Child),
                Err(Error::NotShown)
            );
            self.children = Some([(id_a, a), (id_b, b)]);
            self.probe = Some(probe);
            cx.timer_at("scenario", cx.now() + Duration::from_millis(700));
        }

        fn event(&mut self, cx: &mut Cx<'_, ()>, event: Event) {
            if matches!(event, Event::CloseRequested) {
                cx.exit();
            }
        }

        fn timer_fired(&mut self, cx: &mut Cx<'_, ()>, _: &str) {
            let children = self.children.as_ref().expect("controls started");
            let probe = self.probe.as_ref().expect("adapter started");
            let slot = slots(cx.size(), self.stage != 0)[1];
            let bounds = physical(slot, cx.scale());
            match self.stage {
                0 => {
                    check_bounds(cx, children, false);
                    assert_eq!(*probe.bounds.borrow(), [bounds]);
                    assert_eq!(*probe.shown.borrow(), [true]);
                }
                1 => {
                    check_bounds(cx, children, true);
                    assert_eq!(
                        *probe.bounds.borrow(),
                        [bounds],
                        "unchanged slot is not resent"
                    );
                    let images = children.each_ref().map(|(id, _)| {
                        let image = cx
                            .capture_child(*id, CaptureSource::Child)
                            .expect("print a live control");
                        assert!(
                            image
                                .rgba
                                .as_chunks::<4>()
                                .0
                                .iter()
                                .any(|p| p[..3] != [0, 0, 0])
                        );
                        image
                    });
                    self.captures = Some(images);
                }
                2 => {
                    assert!(!children[1].1.visible(), "a hidden child is not visible");
                    assert_eq!(*probe.bounds.borrow(), [bounds], "hide did not resize");
                    assert_eq!(*probe.shown.borrow(), [true, false]);
                    assert!(
                        children[0].1.visible(),
                        "a parked child keeps its visible style"
                    );
                    // The hide happened inside the scrim frame, after the host had written that
                    // frame's pixels under B and before its present: the window already held
                    // the scrim there, not B's own pixels or an older frame.
                    let want = self.scrim_under_b.expect("the scrim frame was drawn");
                    assert_eq!(
                        probe.under.borrow().first().copied().flatten(),
                        Some(want),
                        "the frame's pixels were under B before it was hidden"
                    );
                    let (_, _, right, bottom) = children[0].1.bounds();
                    assert_eq!((right, bottom), (0, 0));
                    assert_eq!(
                        cx.capture_child(children[0].0, CaptureSource::Child),
                        Err(Error::NotShown)
                    );
                }
                3 => {
                    check_bounds(cx, children, true);
                    assert!(children[1].1.visible());
                    assert_eq!(*probe.bounds.borrow(), [bounds, bounds]);
                    assert_eq!(*probe.shown.borrow(), [true, false, true]);
                    probe.fail.set(true);
                }
                _ => {
                    assert!(children[0].1.visible());
                    assert!(
                        !children[1].1.visible(),
                        "failed move hides a previously shown child"
                    );
                    let attempts = probe.bounds.borrow();
                    assert_eq!(attempts[..2], [bounds, bounds]);
                    assert!(!attempts[2..].is_empty());
                    let failed = physical(slot.inset(8.0), cx.scale());
                    assert!(attempts[2..].iter().all(|b| *b == failed));
                    let shown = probe.shown.borrow();
                    assert_eq!(shown[..3], [true, false, true]);
                    assert_eq!(shown[3..].len(), attempts[2..].len());
                    assert!(shown[3..].iter().all(|shown| !shown));
                    for (id, _) in children {
                        assert!(cx.unregister_child(*id));
                        assert!(!cx.unregister_child(*id));
                        assert_eq!(
                            cx.capture_child(*id, CaptureSource::Child),
                            Err(Error::UnknownChild)
                        );
                    }
                    println!(
                        "Placed two children, moved one, captured both, parked/hidden and restored them. Adapter bounds, visibility, the frame's pixels under a hidden child and failure hide passed."
                    );
                    cx.exit();
                    return;
                }
            }
            self.stage += 1;
            cx.request_redraw_all();
            cx.timer_at("scenario", cx.now() + Duration::from_millis(700));
        }

        fn draw(&mut self, cx: &mut Cx<'_, ()>, p: &mut Painter, _: Rect) {
            let (w, h) = cx.size();
            let area = Rect::new(0.0, 0.0, w, h);
            p.fill(area, rgb(0xf0f4f9));
            p.text(
                Face::Semibold,
                24.0,
                24.0,
                34.0,
                "Native windows in the layout",
                LIGHT.text,
                w - 48.0,
            );
            p.text(
                Face::Ui,
                14.0,
                24.0,
                63.0,
                "A moves from the first slot to the last. B stays in the middle.",
                LIGHT.muted,
                w - 48.0,
            );
            let rects = slots(cx.size(), self.stage != 0);
            for r in rects {
                p.frame(r, 0.0, rgb(0xe0e8f1), rgb(0xa3b2c5));
            }
            if let Some(children) = &self.children {
                for (i, ((id, _), r)) in children.iter().zip(rects).enumerate() {
                    let vis = match (self.stage, i) {
                        (2, 0) => Visibility::Parked,
                        (2, _) => Visibility::Hidden,
                        _ => Visibility::Shown,
                    };
                    let r = if self.stage == 4 && i == 1 {
                        r.inset(8.0)
                    } else {
                        r
                    };
                    cx.place_child(*id, r, vis).expect("submit native slot");
                }
            }
            if self.stage == 2 {
                for (img, r) in self.captures.iter().flatten().zip(rects) {
                    p.image(&img.rgba, img.width, img.height, r, 0.0, 1.0);
                }
                overlay::draw_backdrop(p, &LIGHT, w, h);
                let b = physical(rects[1], cx.scale());
                let (x, y) = ((b.x + b.width / 4) as usize, (b.y + b.height / 4) as usize);
                let at = (y * p.bmp.width as usize + x) * 4;
                self.scrim_under_b =
                    p.bmp.pixels.get(at..at + 3).map(|px| {
                        u32::from(px[2]) | u32::from(px[1]) << 8 | u32::from(px[0]) << 16
                    });
                let card = Rect::new((w - 350.0) / 2.0, h - 114.0, 350.0, 84.0);
                overlay::draw_dialog_card(p, &LIGHT, card);
                p.text(
                    Face::Semibold,
                    16.0,
                    card.x + 16.0,
                    card.y + 25.0,
                    "Both native children are now still images",
                    LIGHT.text,
                    card.w - 32.0,
                );
                p.text(
                    Face::Ui,
                    13.0,
                    card.x + 16.0,
                    card.y + 53.0,
                    "A is parked offscreen. B is hidden.",
                    LIGHT.muted,
                    card.w - 32.0,
                );
                if let Some(path) = self.shot.take() {
                    p.bmp.write_png(&path).expect("write the scrim frame");
                    println!("Scrim screenshot: {}", path.display());
                }
            }
        }
    }

    let mut args = std::env::args_os().skip(1);
    let shot = if args.next().as_deref() == Some(std::ffi::OsStr::new("--shot")) {
        Some(PathBuf::from(args.next().expect("path after --shot")))
    } else {
        None
    };
    host::run(
        Config::new("mdshared-ui: native child windows")
            .size(820.0, 360.0)
            .native_children(true)
            .background_from_env(),
        Demo {
            shot,
            ..Demo::default()
        },
    )
    .expect("run the host");
}

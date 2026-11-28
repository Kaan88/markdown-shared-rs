//! The interactive control rows in the window example. The specimen draws the full matrix.

use mdshared_ui::controls::{
    ChoiceLook, button,
    checkbox::{self, CheckBox, State},
    chip::{self, Chip},
    display,
    radio::{self, OptionItem, RadioGroup},
};
use mdshared_ui::focus::Focus;
use mdshared_ui::gfx::{Face, Painter, Rect};
use mdshared_ui::keys::{KeyName, Mods};
use mdshared_ui::theme::Palette;

const CHECK: Rect = Rect::new(40.0, 310.0, 172.0, 28.0);
const CHECK_LABEL: &str = "Include attachments";
const RADIO: Rect = Rect::new(224.0, 310.0, 168.0, 3.0 * radio::ROW_H);
const CHIP: Rect = Rect::new(416.0, 310.0, 218.0, chip::HEIGHT);
const CARD: Rect = Rect::new(24.0, 266.0, 712.0, 158.0);
const OPTIONS: [OptionItem<'static>; 3] = [
    OptionItem {
        label: "Inbox only",
        disabled: false,
    },
    OptionItem {
        label: "Shared folders",
        disabled: true,
    },
    OptionItem {
        label: "All mail",
        disabled: false,
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Check,
    Radio,
    Remove,
    Add,
}

pub(super) struct Choices {
    check: CheckBox,
    check_rect: Rect,
    radio: RadioGroup,
    radio_layout: radio::Layout,
    chip: Option<Chip>,
}

impl Choices {
    pub(super) fn new() -> Self {
        Self {
            check: CheckBox::new(State::Mixed),
            check_rect: Rect::default(),
            radio: RadioGroup::new(Some(0)),
            radio_layout: radio::Layout::default(),
            chip: Some(recipient()),
        }
    }

    pub(super) fn targets(&self) -> [Target; 3] {
        [
            Target::Check,
            Target::Radio,
            if self.chip.is_some() {
                Target::Remove
            } else {
                Target::Add
            },
        ]
    }

    pub(super) fn hit(&self, x: f32, y: f32) -> Option<Target> {
        if self.check_rect.contains(x, y) {
            Some(Target::Check)
        } else if self.radio_layout.hit(&OPTIONS, x, y).is_some() {
            Some(Target::Radio)
        } else if let Some(chip) = &self.chip {
            chip.remove_rect(CHIP)
                .filter(|r| r.contains(x, y))
                .map(|_| Target::Remove)
        } else {
            CHIP.contains(x, y).then_some(Target::Add)
        }
    }

    pub(super) fn press(&mut self, t: Target, x: f32, y: f32) {
        match t {
            Target::Check => {
                self.check.press(self.check_rect, x, y);
            }
            Target::Radio => {
                self.radio.press_in(&self.radio_layout, &OPTIONS, x, y);
            }
            Target::Remove => {
                if let Some(chip) = &mut self.chip {
                    chip.press(CHIP, x, y);
                }
            }
            Target::Add => {}
        }
    }

    pub(super) fn release(&mut self, t: Target, x: f32, y: f32) {
        match t {
            Target::Check => {
                self.check.release(self.check_rect, x, y);
            }
            Target::Radio => {
                self.radio.release_in(&self.radio_layout, &OPTIONS, x, y);
            }
            Target::Remove => {
                if self
                    .chip
                    .as_mut()
                    .is_some_and(|chip| chip.release(CHIP, x, y))
                {
                    self.chip = None;
                }
            }
            Target::Add if self.hit(x, y) == Some(Target::Add) => self.chip = Some(recipient()),
            Target::Add => {}
        }
    }

    pub(super) fn cancel(&mut self) {
        self.check.cancel();
        self.radio.cancel();
        if let Some(chip) = &mut self.chip {
            chip.cancel();
        }
    }

    pub(super) fn key(&mut self, t: Target, key: &KeyName, mods: Mods, repeat: bool) {
        match t {
            Target::Check if !repeat => {
                self.check.key(key, mods);
            }
            Target::Radio => {
                self.radio.key(&OPTIONS, key, mods);
            }
            Target::Remove
                if !repeat && self.chip.as_ref().is_some_and(|chip| chip.key(key, mods)) =>
            {
                self.chip = None;
            }
            Target::Add if !repeat && button::key(key, mods) => self.chip = Some(recipient()),
            _ => {}
        }
    }

    pub(super) fn draw(
        &mut self,
        p: &mut Painter,
        pal: &Palette,
        focus: &Focus<super::Target>,
        pointer: Option<(f32, f32)>,
        pressed: Option<super::Target>,
        high_contrast: bool,
    ) {
        self.check_rect = checkbox::rect(p, CHECK, CHECK_LABEL);
        self.radio_layout = radio::Layout::new(p, RADIO, &OPTIONS, radio::Orientation::Vertical);
        let look = |t| ChoiceLook {
            hovered: pointer.is_some_and(|(x, y)| self.hit(x, y) == Some(t)),
            pressed: if t == Target::Check {
                self.check.is_held()
            } else {
                pressed == Some(super::Target::Choice(t))
            },
            focused: focus.ring_visible(super::Target::Choice(t)),
            high_contrast,
            ..ChoiceLook::default()
        };
        display::draw_card(p, pal, CARD, high_contrast);
        p.text(
            Face::Semibold,
            14.0,
            CHECK.x,
            288.0,
            "Delivery settings",
            pal.text,
            180.0,
        );
        checkbox::draw(
            p,
            pal,
            self.check_rect,
            CHECK_LABEL,
            self.check.state(),
            look(Target::Check),
        );
        radio::draw_in(
            p,
            pal,
            &self.radio_layout,
            &OPTIONS,
            &self.radio,
            pointer.and_then(|(x, y)| self.radio_layout.hit(&OPTIONS, x, y)),
            look(Target::Radio),
        );
        if let Some(chip) = &self.chip {
            chip::draw(p, pal, CHIP, chip, look(Target::Remove));
        } else {
            let l = look(Target::Add);
            button::draw(
                p,
                pal,
                CHIP,
                "Add recipient",
                button::Kind::Secondary,
                button::Look {
                    hovered: l.hovered,
                    pressed: l.pressed,
                    focused: l.focused,
                    high_contrast,
                    ..button::Look::default()
                },
            );
        }
    }
}

#[cfg(feature = "a11y")]
impl Choices {
    pub(super) fn nodes(&self, tree: &mut mdshared_ui::a11y::Tree) -> [accesskit::NodeId; 3] {
        use mdshared_ui::a11y;

        let check = a11y::id("Attachments");
        let value = match self.check.state() {
            State::Checked => Some(true),
            State::Unchecked => Some(false),
            State::Mixed => None,
        };
        tree.add(
            check,
            a11y::check_box(CHECK_LABEL, "Attachments", self.check_rect, value, false),
        );
        let radio = a11y::radio_group(
            tree,
            "Mail folders",
            "Folders",
            &self.radio_layout,
            &OPTIONS,
            &self.radio,
        );
        let chip = if let Some(chip) = &self.chip {
            let id = a11y::id("Recipient");
            let mut children = vec![a11y::id("RecipientLabel")];
            tree.add(
                children[0],
                a11y::text(chip.label(), "RecipientLabel", CHIP),
            );
            if let Some(r) = chip.remove_rect(CHIP) {
                let remove = a11y::id("RemoveRecipient");
                let name = format!("Remove {}", chip.label());
                tree.add(remove, a11y::button(&name, "RemoveRecipient", r, false));
                children.push(remove);
            }
            tree.add(
                id,
                a11y::group("Recipient chip", "Recipient", CHIP, children),
            );
            id
        } else {
            let id = a11y::id("AddRecipient");
            tree.add(
                id,
                a11y::button("Add recipient", "AddRecipient", CHIP, false),
            );
            id
        };
        [check, radio, chip]
    }

    pub(super) fn node_focused(&self, target: Target) -> Option<accesskit::NodeId> {
        use mdshared_ui::a11y;
        match target {
            Target::Check => Some(a11y::id("Attachments")),
            Target::Radio => {
                let i = self.radio.focus_row(&OPTIONS)?;
                self.radio_layout.rect(i)?;
                Some(a11y::item_id(a11y::id("Folders"), i))
            }
            Target::Remove | Target::Add => Some(a11y::id(if self.chip.is_some() {
                "RemoveRecipient"
            } else {
                "AddRecipient"
            })),
        }
    }

    pub(super) fn action(
        &mut self,
        action: accesskit::Action,
        id: accesskit::NodeId,
    ) -> Option<Target> {
        use accesskit::Action;
        use mdshared_ui::a11y;

        if !matches!(action, Action::Click | Action::Focus) {
            return None;
        }
        let target = if id == a11y::id("Attachments") {
            Target::Check
        } else if id == a11y::id("RemoveRecipient") && self.chip.is_some() {
            Target::Remove
        } else if id == a11y::id("AddRecipient") && self.chip.is_none() {
            Target::Add
        } else {
            let i = OPTIONS.iter().enumerate().position(|(i, row)| {
                !row.disabled
                    && self.radio_layout.rect(i).is_some()
                    && id == a11y::item_id(a11y::id("Folders"), i)
            })?;
            // The focused radio is the selected one, as in keyboard navigation.
            self.radio.set_selected(Some(i));
            return Some(Target::Radio);
        };
        if action == Action::Click {
            self.key(target, &KeyName::Space, Mods::default(), false);
        }
        Some(target)
    }
}

fn recipient() -> Chip {
    Chip::new("alex@example.test").removable()
}

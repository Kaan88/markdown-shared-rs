# A drop-down list and a toggle switch on their own (`mdshared_ui::dropdown`, `toggle`, 2026-11-25)

Roadmap P4, for Purge. `toggle::Toggle` is a switch's value and the press under way on it:
Space turns it over, and a click does when the button goes up on the switch it went down on.
`dropdown::Dropdown<T>` holds options (a value and a label each), the chosen one, and, while it
is open, the `menu::Menu<usize>` of its options. The menu is the model's own, not the caller's,
because the keys of an open drop-down (Up, Down, Enter) act on the menu's highlight; the caller
reaches it through `menu()` and draws it last with `draw_dropdown_menu`. It is placed with
`Menu::around` round the field grown by `MENU_GAP` (4 px) above and below, so it hangs 4 px
under the field, left edges level, and flips above or leftwards where there is no room.

The keys follow a Windows combo box: closed, Space, Enter, Alt+Down, Alt+Up and F4 open it, Up
and Left, Down and Right, Home and End change the choice without opening, and a letter chooses
the next option that begins with it; open, Escape and Tab close with no change. A click opens
it on the release, as the settings dialog does.

Both draw the settings dialog's pixels. Its switch and its drop-down field were moved, unchanged,
to `toggle::switch` and `dropdown::field` (crate-private), and the single-page and the
categorised forms now draw with them. That the forms still draw what they drew is tested
against frozen copies of the old code: `settings::unchanged` compares the single-page form with
its frozen copy, and for the categorised form the tests of `toggle` and `dropdown` hold frozen
copies of its old switch and field (from `feat/anim`, 6e0b9c0). They draw the form's rows (at
rest, under the pointer, pressed, disabled; light and dark; scales 1 and 1.5), wipe each control
to the ground beside it, draw it again with the frozen code and compare every pixel; nudging
the shared code by one px or one colour step makes them fail. Four more tests do the same with
the standalone widgets, which shows they are the forms' controls; those passed before the move
too, but after it they compare shared code with itself. The focus ring is the one
difference: the dialog paints its own with the row's colour inside it; these use
`focus::draw_ring`, which needs no background.

Added to `menu::Menu`: `min_width(w)` (a drop-down's list is at least as wide as its field;
off unless asked) and `highlight(i)` (the keyboard highlight set by index and brought into view).

The list does not cover its field unless not even one row would fit beside it. It is placed as `Menu::around` places a menu, but where it fits
neither below nor above the field it goes to the side with more room, cut to that room, and
scrolls, instead of being pushed over the field (`submenu::around_clear`, crate-private, used
through a crate-private placement of `Menu`; `Menu::around` itself is unchanged). While the list
is open, Up and Down stop at the first and the last option, as WinUI's ComboBox does; a plain
menu still goes round.

Not here: an editable combo box, the labels beside the controls, the menu's closing fade, the
wheel changing a closed drop-down. For a screen reader the caller builds `a11y::combo_box` and
`a11y::switch` (feature `a11y`, added later by W8) from `Dropdown::selected_label` /
`Toggle::on` and `Dropdown::is_open`, with the name and rectangle it has.

Not verified: both were only drawn into bitmaps by tests; neither has run in a window, and the
specimen sheets (`toggle_sheet`, `dropdown_sheet`) have not been seen by a person.

# The mouse on a menu's scrollbar

A menu taller than its room has always drawn a scrollbar, but a press on it chose the row
underneath. Now the thumb is dragged (also off the bar), the track pages and repeats while it is
held, and no row under the bar is lit or chosen. The code is `menu_scrollbar.rs` and
`submenu_scrollbar.rs`, on top of `scroll::BarPointer`.

**What does it by itself.** `Dropdown`, `ComboBox`, `settings::Form` and `settings::pages::Form`.
The application only passes on a timer or a wake for the repeat, and the pointer leaving the
window to a form ([PORTING.md, rule 14](../PORTING.md#4-the-rules-every-application-keeps)).

**What is opt-in.** A `Menu` and a `Cascade` stay as they were until the application gives them
`bar_press`, `pointer_with_bar`, `bar_release`, `let_go` and the repeat's deadline. A cascade sends
each call to the menu under the pointer or to the one held.

**Enter after the bar.** In a menu with a filter field, Enter with no row lit chooses the first
row. Once the bar was used that row may be far out of view, so with an empty query Enter chooses
nothing until the pointer or the keys light a row. A row that is lit all the same (a folder
picker's selection, or one the application keeps in `Menu::hover`) is chosen by Enter or Space
only while its middle is in view. A typed query is still answered with its first match.

**The arrow keys after the bar.** With no row lit, Up and Down in a `Dropdown` light the chosen
option while it is in view, else the first row in view, so the list does not jump. The other
menus start at their first or last row, as before.

**A menu built again.** `Menu::scroll_to(old.scroll())` keeps the place of a menu that replaces
an open one. A cascade does it itself when rows arrive during a drag.

**Not wired.** The edit menus of text fields and areas, `MenuButton`, the breadcrumb and the date
picker's time list ([ROADMAP.md](../ROADMAP.md#small-things-applications-asked-for)).

Verified by headless tests on Windows, the host's routes with a manual clock included:
`menu_scrollbar_tests.rs`, `submenu_scrollbar_tests.rs`, `submenu_picker_tests.rs`,
`dropdown_tests.rs`, `dropdown_input_tests.rs`, `combo_input_tests.rs` and
`settings/list_bar_tests.rs`. Not tried in a live window. Linux and macOS were not run.

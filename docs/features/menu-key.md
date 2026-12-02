# The Menu key (`host::Event::MenuKey`, `keys::is_menu_key`, `keys::opens_context_menu`)

Asked for by mdmail: its app-drawn context menus (message body, list rows) could only be
opened with Shift+F10, because the toolkit gave the keyboard's Menu key (the Apps key, Windows
`VK_APPS`, winit `NamedKey::ContextMenu`) no name. `keys::KeyName` is an exhaustive public enum
and `host::KeyPress` has public fields built with literals, so neither changed.

**`keys::is_menu_key(&winit::keyboard::Key) -> bool`.** True for `NamedKey::ContextMenu`,
whatever modifiers are held. `key_name` still gives that key no name.
**`keys::opens_context_menu(&Key, Mods) -> bool`.** One check for an application that reads
winit events itself: true for the Menu key, and for Shift+F10 with no Ctrl and no Alt.

**`host::Event::MenuKey { mods, repeat }`.** The host sends it when the Menu key goes down,
instead of the `Event::Key(KeyPress { name: None, .. })` it sent before (`host::input::key`
does the reduction). Every other key without a name is still a nameless `Event::Key`. `Event` is
`non_exhaustive`, so an application that ignores the variant behaves as it did, except that the
Menu key no longer arrives as a nameless key press (it had no text and no name, so nothing in
the toolkit used it). Document for applications: open the focused thing's context menu as for
Shift+F10.

**Widgets that answer it.** The host routes of `textfield::FieldInput` (`event`, `route`, and
the managed route used with the host's input method), and through it `controls::FramedField`
(`on_event`, `input_event`) and `rename::Rename`, and `textarea::TextArea` (`on_event`) open
their edit menu at the caret on `MenuKey`, by the same call as Shift+F10: the same menu in the
same place. The area must have the keyboard (`focused`); with the menu already open the event is
one more key the menu takes (it neither closes nor moves it), as Shift+F10 is. A held key repeats
exactly as a held Shift+F10 does: `repeat` changes nothing.

**What is not wired, on purpose.** Entry points that take a `KeyName` cannot see this key:
`FieldInput::key`, `TextArea::key`, `palette::Palette::key_with_menu`, and the like. A caller
that does not use the host translates it: when `keys::is_menu_key` is true, call the same method
with `KeyName::F(10)` and Shift held. `plan::PlanScreen::key` and `key_with_menu` already take
the Menu key as a flag (`menu_key`), so pass `keys::is_menu_key(..)` there.

**Platforms.** The key exists on most Windows and many Linux keyboards. Most Mac keyboards and
many laptops have none, so macOS and often Linux never send it; Shift+F10 stays the way there.

What was run: on Windows with Rust 1.99.1, the unit tests named `menu_key` (the winit key to the
event, the truth tables, the three hosted widgets and the framed field and rename routes) and
the commands in the pull request. Not run: Linux, macOS, and a real Menu key in a real window.
Not seen by a person.

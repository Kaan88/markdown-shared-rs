# The window's Gfx in events, and a framed field that redraws only itself (`host::Cx::gfx`, `FramedField::on_event`, 2026-11-29, `feat/l18-cx-gfx`, roadmap L18)

Hit-testing shaped text in an event needs a `Gfx`. Inside `App::event` the host did not lend the
window's, so host applications kept a second one (sozluk, Barbican) or a thread-local one
(claude-switch): two sets of font caches, and text that could be measured differently from how it
was drawn. `Cx::gfx()` now lends the window's own `Gfx` (the one frames are drawn with,
`Config::fonts` included) for every call outside a draw: events, messages, named timers, `start`
and the accessibility tree. It is `None` during `App::draw`, where the painter holds it (`p.gfx`).
It is a plain reborrow of a field the host owns, so there is no `RefCell`, no lock and no
`unsafe`, nothing for an application to make panic, and nothing is done when it is not asked for.

Routes that use it and take no `Gfx` argument: `FieldInput::on_event` and `on_timer` (the same
routing and whole-window redraw as `event` and `timer_fired`), and `FramedField::on_event` and
`on_timer`. All four answer `Unused` during a draw.

`FramedField::on_event` and `on_timer` do not redraw the whole window per keystroke as
`input_event` does (a full repaint at 4K). They ask for the field's `damage_rect` (the box, with
the error band under it while there is a message), the open edit menu's `edit_menu_bounds` before
the event, and its bounds after, so a menu that closed or moved is cleared from where it was. A
menu that has just opened is placed only when `FieldInput::draw_menu` draws it, in the area the
application gives there, so that one event asks for the whole window, once per opening. What the
application changes in answer (a list filtered on `Edited`, the old focus on `Focus`) is its own
to redraw. `FramedField::input_event` keeps its whole-window redraw, so an application that relied
on it behaves as before (AGENTS.md's compatibility rule); moving to `on_event` is the opt-in.
`FramedField::damage_rect` is new and public.

`examples/host.rs` shows a search field in the title row, as Barbican has: its hit comes before
the `Title` target, at least `chrome::DRAG_MIN` of row is left empty for the drag, double-click
and snap layouts, and typing goes to it while it has the focus.

**Run and not run.** Windows, Rust 1.99.1: fmt; clippy with warnings as errors for the workspace,
the full feature set, `host` and `host,a11y`; the release `mdshared-ui` tests under `host::`,
`controls`, `settings` (302) and `textfield` (75). New: headless tests of the damage for a
keystroke, a caret move (with and without an error band), an event that changes nothing, a menu
opening and a menu closing (Escape, focus loss, a press outside); a pixel test that `damage_rect`
holds every pixel `draw` paints on four palettes, and `None` for nonsense rectangles. `Cx::gfx`
and the `on_*` routes have no headless test (a `Cx` needs a window). The host example ran for two
seconds on Windows and drew only the body field's blink after the first frame. Written by a
Claude worker, reviewed by the lead. Not run: typing, a drag or the edit menu in a running window;
Linux and macOS (CI only). Not seen by a person.
